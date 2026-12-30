//! „Bot prüfen“ im Dashboard: fragt Discord direkt und sagt, was fehlt und was hilft.

use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

use serde::Serialize;
use serenity::all::{GuildId, Http, UserId};

use super::{
    any, classify, commands, custom, describe_german,
    settings::view,
    setup::{inspect, needed, Look, Seen},
    Granted, NEED_CONTENT, NEED_MEMBERS,
};
use crate::manager::{Bot, Exit, Status};

/// Mehr Server auf einmal zu fragen dauert zu lange.
const MAX_SERVERS: usize = 20;
const PATIENCE: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Good,
    /// Läuft, aber nicht alles.
    Note,
    Bad,
}

#[derive(Debug, Serialize)]
pub struct Finding {
    pub state: State,
    pub title: String,
    pub text: String,
    /// Was sich dagegen tun lässt, für die Schaltfläche daneben.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub help: Option<&'static str>,
}

fn finding(state: State, title: impl Into<String>, text: impl Into<String>) -> Finding {
    Finding {
        state,
        title: title.into(),
        text: text.into(),
        help: None,
    }
}

pub async fn run(bot: &Bot, http: &Http) -> Vec<Finding> {
    let mut all = vec![];
    let began = Instant::now();
    let me = match tokio::time::timeout(PATIENCE, http.get_current_user()).await {
        Ok(Ok(me)) => me.id,
        Ok(Err(e)) => {
            let refused = matches!(classify(&e), Exit::Fatal(_));
            let mut bad = match refused {
                true => finding(
                    State::Bad,
                    "Token",
                    "Discord lehnt das Token ab. Erzeuge im Developer Portal unter „Bot“ ein neues und hinterlege es hier.",
                ),
                false => finding(State::Bad, "Discord", describe_german(&e)),
            };
            bad.help = refused.then_some("token");
            return vec![bad];
        }
        Err(_) => {
            let text = "Discord antwortet nicht. Prüfe die Internetverbindung dieses Rechners.";
            return vec![finding(State::Bad, "Discord", text)];
        }
    };
    let took = began.elapsed().as_millis();
    let text = format!("Discord erkennt das Token an und antwortet in {took} ms.");
    all.push(finding(State::Good, "Token", text));

    all.push(connection(bot));
    let (intents, registered, music, cards) = futures::join!(
        intents(bot, http),
        registered(bot, http),
        music(bot),
        cards(bot)
    );
    all.extend(intents);
    all.extend(registered);
    all.extend(music);
    all.extend(cards);
    if bot.has("ai") && bot.ai_key().is_none() {
        let mut note = finding(
            State::Note,
            "KI-Chat",
            "Es ist noch kein API-Schlüssel hinterlegt, der KI-Chat antwortet deshalb nicht.",
        );
        note.help = Some("ai");
        all.push(note);
    }
    all.extend(servers(bot, http, me).await);
    all
}

fn connection(bot: &Bot) -> Finding {
    let view = bot.view();
    let title = "Verbindung";
    match view.status {
        Status::Online => {
            let count = view.guilds.unwrap_or_default();
            let servers = if count == 1 { "Server" } else { "Servern" };
            let mut text = format!("Der Bot ist online und auf {count} {servers}.");
            if let Some(latency) = view.pulse.and_then(|p| p.latency) {
                text.push_str(&format!(" Laufzeit zu Discord: {latency} ms."));
            }
            finding(State::Good, title, text)
        }
        Status::Stopped => {
            let mut note = finding(State::Note, title, "Der Bot ist gestoppt.");
            note.help = Some("start");
            note
        }
        Status::Starting => finding(State::Note, title, "Der Bot verbindet sich gerade."),
        _ => {
            let text = view
                .error
                .unwrap_or_else(|| "Der Bot verbindet sich neu.".into());
            finding(State::Bad, title, text)
        }
    }
}

async fn intents(bot: &Bot, http: &Http) -> Option<Finding> {
    if !any(bot, &NEED_MEMBERS) && !any(bot, &NEED_CONTENT) {
        return None;
    }
    let title = "Freigaben im Developer Portal";
    let info = tokio::time::timeout(PATIENCE, http.get_current_application_info()).await;
    let Some(flags) = info.ok().and_then(Result::ok).and_then(|i| i.flags) else {
        let text = "Discord sagt gerade nicht, welche Intents eingeschaltet sind.";
        return Some(finding(State::Note, title, text));
    };
    Some(match Granted::new(flags).warning(bot) {
        Some(text) => {
            let mut bad = finding(State::Bad, title, text);
            bad.help = Some("portal");
            bad
        }
        None => finding(
            State::Good,
            title,
            "Alle nötigen Intents sind eingeschaltet.",
        ),
    })
}

/// Vergleicht die Befehle bei Discord mit denen, die der Bot haben sollte.
async fn registered(bot: &Bot, http: &Http) -> Option<Finding> {
    if bot.view().status != Status::Online {
        return None;
    }
    let title = "Slash-Befehle";
    let known = tokio::time::timeout(PATIENCE, http.get_global_commands()).await;
    let known: HashSet<_> = match known {
        Ok(Ok(all)) => all.into_iter().map(|c| c.name).collect(),
        _ => {
            let text = "Discord nennt gerade nicht, welche Befehle angemeldet sind.";
            return Some(finding(State::Note, title, text));
        }
    };
    let wanted = commands(bot);
    let names = wanted.iter().filter_map(|c| {
        let c = serde_json::to_value(c).ok()?;
        Some(c["name"].as_str()?.to_owned())
    });
    let gone: Vec<_> = names.filter(|n| !known.contains(n)).collect();
    if gone.is_empty() {
        let text = format!(
            "Alle {} Befehle sind bei Discord angemeldet. Fehlt einer in der Auswahl, lade Discord mit Strg+R neu.",
            wanted.len()
        );
        return Some(finding(State::Good, title, text));
    }
    let names = gone.iter().take(10).map(|n| format!("/{n}"));
    let names = names.collect::<Vec<_>>().join(", ");
    let mut bad = finding(
        State::Bad,
        title,
        format!("Bei Discord fehlen: {names}. Ein Neustart des Bots meldet sie neu an."),
    );
    bad.help = Some("restart");
    Some(bad)
}

// Ein funktionierender Audiodecoder sagt nichts über Schriftarten und drawtext aus.
async fn cards(bot: &Bot) -> Option<Finding> {
    if !bot.has("levels") && !bot.has("welcome") {
        return None;
    }
    let sample = super::card::Card {
        avatar: None,
        title: "Begrüßung".into(),
        right: "Rang 1".into(),
        lines: vec!["Test".into()],
        bar: Some(0.5),
    };
    let png = super::card::render(&sample).await;
    let title = "Bildkarten";
    if png.is_some_and(|bytes| bytes.starts_with(b"\x89PNG")) {
        return Some(finding(
            State::Good,
            title,
            "FFmpeg konnte eine Testkarte mit Schrift zeichnen.",
        ));
    }
    let mut hint = "Der Bot verwendet nur Text. Prüfe, ob FFmpeg den Filter „drawtext“ und eine passende Schriftart hat.".to_owned();
    if cfg!(target_os = "macos") {
        hint.push_str(" Unter macOS brauchst du dafür meist ffmpeg-full von Homebrew.");
    }
    Some(finding(State::Note, title, hint))
}

async fn music(bot: &Bot) -> Option<Finding> {
    if !bot.has("music") {
        return None;
    }
    let title = "Musik";
    if !super::music::has_ffmpeg().await {
        let text = "FFmpeg fehlt auf diesem Rechner. Ohne FFmpeg spielt der Bot nichts ab. Lege es neben das Programm oder installiere es.";
        return Some(finding(State::Bad, title, text));
    }
    Some(match super::music::has_ytdlp() {
        true => finding(State::Good, title, "FFmpeg und yt-dlp sind da."),
        false => finding(
            State::Note,
            title,
            "yt-dlp fehlt auf diesem Rechner. Hochgeladene Dateien und direkte Adressen laufen trotzdem.",
        ),
    })
}

async fn servers(bot: &Bot, http: &Http, me: UserId) -> Vec<Finding> {
    let all = bot.view().servers;
    let ids = all
        .iter()
        .filter_map(|s| s.id.parse().ok().filter(|id| *id != 0));
    let ids = ids.take(MAX_SERVERS).map(GuildId::new);
    let checks = ids.map(|id| tokio::time::timeout(PATIENCE, server(bot, http, me, id)));
    let mut found = vec![];
    for (check, server) in futures::future::join_all(checks)
        .await
        .into_iter()
        .zip(&all)
    {
        let title = format!("Server „{}“", server.name);
        let finding = match check {
            Ok(Ok(look)) => judge(title, bot, look),
            Ok(Err(e)) => finding(State::Note, title, describe_german(&e)),
            Err(_) => finding(State::Note, title, "Discord antwortet gerade nicht."),
        };
        found.push(finding);
    }
    if all.len() > MAX_SERVERS {
        let text = format!("Geprüft sind die ersten {MAX_SERVERS} von {}.", all.len());
        found.push(finding(State::Note, "Weitere Server", text));
    }
    found
}

struct Checked {
    look: Look,
    /// Namen zu allem, was in `look` nur als Nummer steht.
    closed: Vec<(String, Vec<&'static str>)>,
    high: Vec<String>,
    custom: Vec<String>,
}

async fn server(bot: &Bot, http: &Http, me: UserId, guild: GuildId) -> serenity::Result<Checked> {
    let (info, channels, member) = futures::try_join!(
        http.get_guild(guild),
        http.get_channels(guild),
        http.get_member(guild, me),
    )?;
    let store = bot.store();
    let settings = view(&store, guild);
    let find = |id| channels.iter().find(|c| c.id == id);
    let mut look = Look::default();
    let seen = Seen {
        guild,
        roles: &info.roles,
        rights: info.member_permissions(&member),
        within: &|id| Some(info.user_permissions_in(find(id)?, &member)),
    };
    inspect(&mut look, bot, &settings, &member, seen);
    let closed = look.closed.iter().map(|(id, gaps)| {
        let name = find(*id).map_or_else(String::new, |c| format!("#{}", c.name));
        (name, gaps.clone())
    });
    let high = look.high.iter().filter_map(|id| info.roles.get(id));
    Ok(Checked {
        closed: closed.collect(),
        high: high.map(|r| format!("@{}", r.name)).collect(),
        custom: match bot.has("custom") {
            true => custom::troubles(
                &store,
                guild,
                |id| find(id).is_some(),
                |id| info.roles.contains_key(&id) && !look.high.contains(&id),
            ),
            false => vec![],
        },
        look,
    })
}

fn judge(title: String, bot: &Bot, checked: Checked) -> Finding {
    let Checked {
        look,
        closed,
        high,
        custom,
    } = checked;
    let mut bad = vec![];
    if !look.missing.is_empty() {
        bad.push(format!(
            "Dem Bot fehlt: {}. Lade ihn über die Bot-Map neu ein oder ergänze das bei seiner Rolle.",
            look.missing.join(", ")
        ));
    }
    for (channel, gaps) in closed {
        bad.push(format!("In {channel} fehlt ihm: {}.", gaps.join(", ")));
    }
    if !look.gone.is_empty() {
        bad.push("Ein eingestellter Kanal oder eine Rolle wurde gelöscht. Wähle dort neu.".into());
    }
    bad.extend(custom);
    if !bad.is_empty() {
        let mut bad = finding(State::Bad, title, bad.join(" "));
        bad.help = Some("map");
        return bad;
    }
    // Rollen über dem Bot sind oft Absicht, etwa die der Serverleitung.
    let gives_roles = needed(bot).contains(&28);
    if gives_roles && !high.is_empty() {
        let mut names = high.iter().take(5).cloned().collect::<Vec<_>>().join(", ");
        if high.len() > 5 {
            names.push_str(&format!(" und {} weitere", high.len() - 5));
        }
        let text = format!(
            "Alle Rechte sind da. Diese Rollen stehen über der des Bots, er kann sie nicht vergeben: {names}."
        );
        return finding(State::Good, title, text);
    }
    finding(State::Good, title, "Alle Rechte sind da.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn servers_are_judged_by_what_is_missing() {
        let bot = Bot::for_test(&["welcome"]);
        let checked = |missing: Vec<&'static str>, custom: Vec<String>| Checked {
            look: Look {
                missing,
                ..Look::default()
            },
            closed: vec![],
            high: vec!["@Leitung".into()],
            custom,
        };
        let good = judge("A".into(), &bot, checked(vec![], vec![]));
        assert_eq!(good.state, State::Good);
        assert!(good.text.contains("@Leitung"));
        let bad = judge("A".into(), &bot, checked(vec!["Rollen verwalten"], vec![]));
        assert_eq!((bad.state, bad.help), (State::Bad, Some("map")));
        let custom = checked(vec![], vec!["`/x` ist kaputt.".into()]);
        assert_eq!(judge("A".into(), &bot, custom).state, State::Bad);
    }

    #[test]
    fn stopped_bots_offer_a_start() {
        let found = connection(&Bot::for_test(&[]));
        assert_eq!((found.state, found.help), (State::Note, Some("start")));
    }
}
