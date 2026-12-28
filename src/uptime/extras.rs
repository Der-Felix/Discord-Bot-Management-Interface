//! Was ein Bot auf der Statusseite ausser seinem Zustand zeigt. Jede Angabe waehlt der
//! Besitzer einzeln, ohne seine Wahl steht dort nichts davon.

use std::{collections::HashMap, time::Duration};

use axum::body::Bytes;
use futures::{future::join_all, StreamExt};
use rusqlite::{params, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{feeds::tidy, Monitor, Result};
use crate::{
    discord::kit::now,
    manager::{lock, Facts, Watch},
};

/// Neu in Fassung 10. `extras` ist eine Liste aus `Extra`.
pub const SCHEMA: &str = "
ALTER TABLE status ADD COLUMN extras TEXT NOT NULL DEFAULT '[]';
ALTER TABLE status ADD COLUMN about TEXT NOT NULL DEFAULT '';
";

const MAX_ABOUT: usize = 300;
const MAX_PICTURE: usize = 512 * 1024;
/// Danach lohnt sich der naechste Versuch, wenn ein Bild nicht zu bekommen war.
const RETRY: u64 = 600;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Extra {
    Picture,
    Servers,
    Members,
    Since,
    Latency,
    Commands,
    Modules,
    Invite,
    Song,
}

/// Was der Besitzer eingestellt hat.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Choice {
    pub extras: Vec<Extra>,
    pub about: String,
}

/// Die gewaehlten Angaben. Was fehlt, ist nicht freigegeben oder gerade unbekannt.
#[derive(Debug, Default, Serialize)]
pub(super) struct Told {
    #[serde(skip_serializing_if = "String::is_empty")]
    about: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    picture: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    servers: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    members: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    since: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    latency: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    commands: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    modules: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    invite: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    song: Option<String>,
}

pub(super) fn told(choice: Choice, facts: &Facts, picture: Option<String>) -> Told {
    let has = |extra| choice.extras.contains(&extra);
    Told {
        picture: picture.filter(|_| has(Extra::Picture)),
        servers: facts.servers.filter(|_| has(Extra::Servers)),
        members: facts.members.filter(|_| has(Extra::Members)),
        since: facts.since.filter(|_| has(Extra::Since)),
        latency: facts.latency.filter(|_| has(Extra::Latency)),
        commands: has(Extra::Commands).then_some(facts.commands),
        modules: has(Extra::Modules).then(|| facts.modules.clone()),
        invite: facts.invite.clone().filter(|_| has(Extra::Invite)),
        song: facts.song.clone().filter(|_| has(Extra::Song)),
        about: choice.about,
    }
}

pub(super) fn chosen(tx: &Transaction, bot: &str) -> Result<Choice> {
    let query = "SELECT extras, about FROM status WHERE bot = ?1";
    let found = tx.query_row(query, [bot], |r| Ok((r.get::<_, String>(0)?, r.get(1)?)));
    let Some((extras, about)) = found.optional()? else {
        return Ok(Choice::default());
    };
    let extras = serde_json::from_str(&extras).unwrap_or_default();
    Ok(Choice { extras, about })
}

/// Ein Profilbild, wie es die Statusseite selbst ausliefert. Wuerde der Browser es bei
/// Discord holen, erfuehre Discord die Adresse jedes Besuchers.
#[derive(Clone)]
pub struct Picture {
    /// Woher es stammt.
    from: String,
    /// `None`: Beim letzten Versuch war nichts zu bekommen.
    file: Option<(&'static str, Bytes)>,
    print: String,
    at: u64,
}

pub(super) type Pictures = HashMap<String, Picture>;

pub(super) fn path(pictures: &Pictures, bot: &str) -> Option<String> {
    let found = pictures.get(bot).filter(|p| p.file.is_some())?;
    // Der Zusatz aendert sich mit dem Bild, sonst zeigte der Browser das alte.
    Some(format!("/bild/{bot}?v={}", found.print))
}

/// Nur Bilder von Discord und nur klein.
fn source(raw: &str) -> Option<reqwest::Url> {
    let mut url = reqwest::Url::parse(raw).ok()?;
    let ok = url.scheme() == "https"
        && url.host_str() == Some("cdn.discordapp.com")
        && url.port().is_none()
        && url.path().contains("avatars/");
    url.set_query(Some("size=128"));
    ok.then_some(url)
}

/// Was die Datei wirklich ist, gleich was der Absender behauptet.
fn kind(file: &[u8]) -> Option<&'static str> {
    match file {
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [0xff, 0xd8, 0xff, ..] => Some("image/jpeg"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        _ => None,
    }
}

async fn fetch(client: reqwest::Client, from: &str) -> Option<(&'static str, Bytes)> {
    let answer = client.get(source(from)?).send().await.ok()?;
    let mut parts = answer.error_for_status().ok()?.bytes_stream();
    let mut file = vec![];
    while let Some(part) = parts.next().await {
        file.extend_from_slice(&part.ok()?);
        if file.len() > MAX_PICTURE {
            return None;
        }
    }
    Some((kind(&file)?, file.into()))
}

impl Monitor {
    /// Das Bild eines Bots, solange er es zeigt.
    pub fn picture(&self, bot: &str) -> Option<(&'static str, Bytes)> {
        lock(&self.pictures).get(bot)?.file.clone()
    }

    /// Holt neue Profilbilder und vergisst die, die niemand mehr zeigt. Wahr, wenn sich
    /// etwas geaendert hat.
    pub(super) async fn fetch_pictures(&self, bots: &[Watch]) -> bool {
        let wanted = self.change(|tx| {
            let query = "SELECT bot FROM status WHERE shown = 1
                         AND EXISTS (SELECT 1 FROM json_each(extras) WHERE value = 'picture')";
            let mut query = tx.prepare_cached(query)?;
            let all = query.query_map([], |r| r.get(0))?;
            Ok(all.collect::<rusqlite::Result<Vec<String>>>()?)
        });
        let Ok(wanted) = wanted.await else {
            return false;
        };
        let at = now();
        let faces = bots.iter().filter(|bot| wanted.contains(&bot.id));
        let faces = faces.filter_map(|bot| Some((&bot.id, bot.facts.avatar.as_ref()?)));
        let faces: HashMap<_, _> = faces.collect();
        let missing: Vec<_> = {
            let mut own = lock(&self.pictures);
            // Ist ein Bot nur kurz weg, fehlt die Adresse, das Bild gilt aber weiter.
            own.retain(|bot, _| wanted.contains(bot));
            let known = |bot: &str, from: &str| {
                own.get(bot).is_some_and(|p| {
                    p.from == from && (p.file.is_some() || at.saturating_sub(p.at) < RETRY)
                })
            };
            let new = faces.into_iter().filter(|(bot, from)| !known(bot, from));
            // Der Rest kommt bei der naechsten Messung.
            new.take(8).collect()
        };
        let client = reqwest::Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(8))
            .build();
        let (false, Ok(client)) = (missing.is_empty(), client) else {
            return false;
        };
        let load = missing.into_iter().map(|(bot, from)| {
            let client = client.clone();
            async move { (bot.clone(), from.clone(), fetch(client, from).await) }
        });
        for (bot, from, file) in join_all(load).await {
            let print = file.as_ref().map(|(_, file)| {
                let print = Sha256::digest(file);
                print[..6].iter().map(|b| format!("{b:02x}")).collect()
            });
            let print = print.unwrap_or_default();
            let new = Picture {
                from,
                file,
                print,
                at,
            };
            lock(&self.pictures).insert(bot, new);
        }
        true
    }

    /// Aendert, was die Statusseite ueber einen Bot sagt. Was fehlt, bleibt.
    pub async fn show(
        &self,
        bot: &str,
        shown: bool,
        extras: Option<Vec<Extra>>,
        about: Option<&str>,
    ) -> Result<()> {
        let bot = self.find(bot).await?.id;
        let about = about.map(|text| tidy(text, "Die Beschreibung", 0, MAX_ABOUT));
        let about = about.transpose()?;
        let extras = extras.map(|mut extras| {
            extras.sort_by_key(|extra| *extra as u8);
            extras.dedup();
            serde_json::json!(extras).to_string()
        });
        self.change(move |tx| {
            let query = "INSERT INTO status (bot, shown, extras, about)
                         VALUES (?1, ?2, coalesce(?3, '[]'), coalesce(?4, ''))
                         ON CONFLICT DO UPDATE SET shown = ?2,
                         extras = coalesce(?3, extras), about = coalesce(?4, about)";
            tx.execute(query, params![bot, shown, extras, about])?;
            Ok(())
        })
        .await?;
        self.refresh(now()).await;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_chosen_facts_leave_the_server() {
        let facts = Facts {
            avatar: Some("https://cdn.discordapp.com/avatars/1/a.webp".into()),
            servers: Some(3),
            members: Some(1200),
            since: Some(5),
            latency: Some(40),
            commands: 7,
            modules: vec!["music".into()],
            invite: Some("https://discord.com/oauth2/authorize".into()),
            song: Some("Lied".into()),
        };
        let json = |extras: Vec<Extra>| {
            let choice = Choice {
                extras,
                about: String::new(),
            };
            serde_json::to_value(told(choice, &facts, Some("/bild/x".into()))).unwrap()
        };
        assert_eq!(json(vec![]), serde_json::json!({}));
        for (extra, key) in [
            (Extra::Picture, "picture"),
            (Extra::Servers, "servers"),
            (Extra::Members, "members"),
            (Extra::Since, "since"),
            (Extra::Latency, "latency"),
            (Extra::Commands, "commands"),
            (Extra::Modules, "modules"),
            (Extra::Invite, "invite"),
            (Extra::Song, "song"),
        ] {
            let own = json(vec![extra]);
            let keys: Vec<_> = own.as_object().unwrap().keys().collect();
            assert_eq!(keys, [key]);
        }
    }

    #[test]
    fn the_page_calls_modules_like_the_dashboard() {
        let (page, script) = (
            include_str!("../../web/status.js"),
            include_str!("../../web/app.js"),
        );
        for module in crate::manager::MODULES {
            let start = format!("\n  {module}: [\"");
            let name = script.split_once(&start).unwrap().1;
            let name = name.split('"').next().unwrap();
            assert!(
                page.contains(&format!("\n  {module}: \"{name}\",\n")),
                "{module}"
            );
        }
    }

    #[tokio::test]
    #[ignore = "braucht Internet"]
    async fn discord_delivers_a_picture() {
        let client = reqwest::Client::new();
        let picture = fetch(client, "https://cdn.discordapp.com/embed/avatars/0.png").await;
        let (kind, file) = picture.unwrap();
        assert!(kind == "image/png" && file.len() > 100);
    }

    #[test]
    fn pictures_come_from_discord_only_and_are_pictures() {
        let good = source("https://cdn.discordapp.com/avatars/1/a.webp?size=1024").unwrap();
        assert_eq!(good.query(), Some("size=128"));
        for bad in [
            "http://cdn.discordapp.com/avatars/1/a.webp",
            "https://cdn.discordapp.com.example.org/avatars/1/a.webp",
            "https://cdn.discordapp.com:8443/avatars/1/a.webp",
            "https://127.0.0.1/avatars/1/a.webp",
            "https://cdn.discordapp.com/attachments/1/2/a.webp",
            "x",
        ] {
            assert!(source(bad).is_none(), "{bad}");
        }
        assert_eq!(kind(b"\x89PNG\r\n"), Some("image/png"));
        assert_eq!(kind(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        for bad in [&b"<svg onload=alert(1)>"[..], b"<html>", b"", b"RIFF"] {
            assert_eq!(kind(bad), None);
        }
    }
}
