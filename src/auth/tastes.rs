//! Was jedes Konto fuer sich selbst einstellt: der Aufbau der Seite, eigene Dashboards und
//! die Anordnung der Bot-Map. Es aendert nur, was dieses Konto sieht, nie ein Recht.

use std::collections::HashMap;

use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{Map, Value};

use super::{invalid, Auth, Denied, Result};

const MAX_BOARDS: usize = 8;
const MAX_ITEMS: usize = 40;
const MAX_LINKS: usize = 20;
const MAX_NAME: usize = 40;
const MAX_TEXT: usize = 4000;
const MAX_URL: usize = 2000;
/// So gross darf eine Einstellung hoechstens sein.
pub const MAX: usize = 128 * 1024;
/// So weit laesst sich ein Symbol der Bot-Map verschieben.
const FAR: i16 = 2000;

/// Wie sich die Seite beim Laden aufbaut und womit sie beginnt.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Look {
    /// Prozent des ueblichen Effekts, 0 schaltet ihn aus.
    pub strength: u16,
    /// Dauer in Zehntelsekunden.
    pub length: u16,
    pub start: Start,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Start {
    Home,
    Board,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Board {
    name: String,
    items: Vec<Item>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Item {
    /// Leer: der uebliche Titel.
    title: String,
    /// Breite in Spalten und Hoehe in Zeilen.
    w: u8,
    h: u8,
    thing: Thing,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
enum Thing {
    Cpu,
    Memory,
    Disk,
    Program,
    Clock,
    Bots,
    Trouble,
    Bot { bot: String },
    Uptime { bot: String },
    Log { bot: String },
    Text { text: String },
    Links { links: Vec<Link> },
    Frame { url: String },
    Feed { feed: String },
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Link {
    name: String,
    url: String,
}

/// Je Bot, wie weit ein Symbol von seinem ueblichen Platz entfernt ist.
type Places = HashMap<String, HashMap<String, [i16; 2]>>;

/// Eine Adresse, die der Browser oeffnen darf. `javascript:` und aehnliches faellt weg.
fn address(raw: &str, only_https: bool) -> Result<String> {
    let url = reqwest::Url::parse(raw.trim()).ok();
    let url = url.filter(|url| {
        let scheme = url.scheme();
        (scheme == "https" || scheme == "http" && !only_https)
            && url.has_host()
            && url.username().is_empty()
            && url.password().is_none()
            && url.as_str().len() <= MAX_URL
    });
    match url {
        Some(url) => Ok(url.into()),
        None if only_https => {
            invalid("Einbetten lassen sich nur Adressen, die mit https:// beginnen.")
        }
        None => invalid("Ein Link muss mit https:// oder http:// beginnen."),
    }
}

fn short(text: &mut String, what: &str, most: usize) -> Result<()> {
    *text = text.trim().to_owned();
    match text.chars().count() <= most {
        true => Ok(()),
        false => invalid(format!("{what}: höchstens {most} Zeichen.")),
    }
}

fn check_look(look: &mut Look) -> Result<()> {
    if look.strength > 200 || !(5..=100).contains(&look.length) {
        return invalid("Der Effekt geht von 0 bis 200 % und dauert 0,5 bis 10 Sekunden.");
    }
    Ok(())
}

fn check_boards(boards: &mut Vec<Board>) -> Result<()> {
    if boards.len() > MAX_BOARDS {
        return invalid(format!(
            "Es sind höchstens {MAX_BOARDS} Dashboards möglich."
        ));
    }
    for board in boards {
        short(&mut board.name, "Name des Dashboards", MAX_NAME)?;
        if board.name.is_empty() {
            return invalid("Gib dem Dashboard einen Namen.");
        }
        if board.items.len() > MAX_ITEMS {
            return invalid(format!(
                "Auf ein Dashboard passen höchstens {MAX_ITEMS} Kacheln."
            ));
        }
        for item in &mut board.items {
            short(&mut item.title, "Titel", MAX_NAME)?;
            item.w = item.w.clamp(1, 4);
            item.h = item.h.clamp(1, 8);
            match &mut item.thing {
                Thing::Text { text } => short(text, "Text", MAX_TEXT)?,
                Thing::Frame { url } => *url = address(url, true)?,
                Thing::Links { links } => {
                    if links.len() > MAX_LINKS {
                        return invalid(format!("Höchstens {MAX_LINKS} Links je Kachel."));
                    }
                    for link in links {
                        short(&mut link.name, "Name des Links", MAX_NAME)?;
                        link.url = address(&link.url, false)?;
                    }
                }
                Thing::Bot { bot: id }
                | Thing::Uptime { bot: id }
                | Thing::Log { bot: id }
                | Thing::Feed { feed: id } => short(id, "Auswahl", MAX_NAME)?,
                _ => {}
            }
        }
    }
    Ok(())
}

fn check_places(places: &mut Places) -> Result<()> {
    if places.len() > 1000 || places.values().any(|all| all.len() > 200) {
        return invalid("Das sind zu viele verschobene Symbole.");
    }
    for bot in places.values_mut() {
        for place in bot.values_mut().flatten() {
            *place = (*place).clamp(-FAR, FAR);
        }
        bot.retain(|name, place| name.len() <= 60 && *place != [0, 0]);
    }
    places.retain(|_, all| !all.is_empty());
    Ok(())
}

fn read<T: DeserializeOwned + Serialize>(
    raw: Value,
    check: impl FnOnce(&mut T) -> Result<()>,
) -> Result<String> {
    let mut new: T = serde_json::from_value(raw)
        .map_err(|_| Denied::Invalid("Diese Einstellung ist unvollständig.".into()))?;
    check(&mut new)?;
    let text = serde_json::to_string(&new).map_err(|_| Denied::Failed)?;
    match text.len() <= MAX {
        true => Ok(text),
        false => invalid("Das ist zu viel auf einmal."),
    }
}

impl Auth {
    /// Alles, was dieses Konto eingestellt hat.
    pub async fn tastes(&self, account: String) -> Result<Map<String, Value>> {
        self.db(move |db| {
            let mut query =
                db.prepare_cached("SELECT key, value FROM tastes WHERE account = ?1")?;
            let all = query.query_map([account], |r| Ok((r.get(0)?, r.get(1)?)))?;
            let all: Vec<(String, String)> = all.collect::<rusqlite::Result<_>>()?;
            let read =
                |(key, value): (String, String)| Some((key, serde_json::from_str(&value).ok()?));
            Ok(all.into_iter().filter_map(read).collect())
        })
        .await
    }

    /// Liefert, was gespeichert wurde. `null` stellt den Anfang wieder her.
    pub async fn set_taste(&self, account: String, key: &str, new: Value) -> Result<Value> {
        let clear = new.is_null();
        let text = match key {
            _ if clear => String::new(),
            "look" => read(new, check_look)?,
            "boards" => read(new, check_boards)?,
            "map" => read(new, check_places)?,
            _ => return Err(Denied::Missing),
        };
        let (key, value) = (key.to_owned(), text.clone());
        self.change(move |tx| {
            match clear {
                true => tx.execute(
                    "DELETE FROM tastes WHERE account = ?1 AND key = ?2",
                    [account, key],
                )?,
                false => tx.execute(
                    "INSERT INTO tastes VALUES (?1, ?2, ?3)
                     ON CONFLICT DO UPDATE SET value = ?3",
                    [account, key, value],
                )?,
            };
            Ok(())
        })
        .await?;
        Ok(serde_json::from_str(&text).unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    async fn chief() -> (Auth, String) {
        let auth = Auth::in_memory();
        let token = auth.set_up("Chef".into(), "ein langes Passwort".into());
        let token = token.await.unwrap();
        let me = auth.who(token, None).await.unwrap().unwrap().0;
        (auth, me.id)
    }

    fn board(thing: Value) -> Value {
        json!([{"name": " Haupt ", "items": [{"title": "", "w": 9, "h": 0, "thing": thing}]}])
    }

    #[tokio::test]
    async fn tastes_belong_to_one_account_and_come_back() {
        let (auth, me) = chief().await;
        assert!(auth.tastes(me.clone()).await.unwrap().is_empty());
        let look = json!({"strength": 150, "length": 40, "start": "board"});
        auth.set_taste(me.clone(), "look", look.clone())
            .await
            .unwrap();
        let saved = auth.set_taste(me.clone(), "boards", board(json!({"kind": "cpu"})));
        let saved = saved.await.unwrap();
        assert_eq!(saved[0]["name"], "Haupt");
        assert_eq!(
            (&saved[0]["items"][0]["w"], &saved[0]["items"][0]["h"]),
            (&json!(4), &json!(1))
        );
        let places = json!({"b": {"hub": [10, 9000], "x": [0, 0]}, "leer": {"x": [0, 0]}});
        let places = auth.set_taste(me.clone(), "map", places).await.unwrap();
        assert_eq!(places, json!({"b": {"hub": [10, 2000]}}));
        assert_eq!(auth.tastes(me.clone()).await.unwrap()["look"], look);
        assert!(auth.tastes("fremd".into()).await.unwrap().is_empty());
        auth.set_taste(me.clone(), "map", Value::Null)
            .await
            .unwrap();
        assert_eq!(auth.tastes(me).await.unwrap().len(), 2);
    }

    #[tokio::test]
    async fn dangerous_or_broken_tastes_are_refused() {
        let (auth, me) = chief().await;
        for (key, value) in [
            (
                "look",
                json!({"strength": 201, "length": 25, "start": "home"}),
            ),
            (
                "look",
                json!({"strength": 100, "length": 0, "start": "home"}),
            ),
            (
                "look",
                json!({"strength": 100, "length": 25, "start": "home", "x": 1}),
            ),
            (
                "boards",
                board(json!({"kind": "frame", "url": "javascript:alert(1)"})),
            ),
            (
                "boards",
                board(json!({"kind": "frame", "url": "http://example.org"})),
            ),
            (
                "boards",
                board(json!({"kind": "frame", "url": "https://a:b@example.org"})),
            ),
            (
                "boards",
                board(json!({"kind": "frame", "url": "data:text/html,x"})),
            ),
            (
                "boards",
                board(json!({"kind": "links", "links": [{"name": "x", "url": "javascript:x"}]})),
            ),
            (
                "boards",
                board(json!({"kind": "text", "text": "x".repeat(MAX_TEXT + 1)})),
            ),
            ("boards", board(json!({"kind": "gibtsnicht"}))),
            ("fremd", json!({})),
        ] {
            let text = value.to_string();
            let done = auth.set_taste(me.clone(), key, value).await;
            assert!(done.is_err(), "{key}: {text}");
        }
        let fine = board(json!({"kind": "frame", "url": "https://example.org/a?b=c"}));
        assert!(auth.set_taste(me, "boards", fine).await.is_ok());
    }
}
