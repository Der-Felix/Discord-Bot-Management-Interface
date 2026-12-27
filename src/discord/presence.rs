//! Status und Aktivität eines Bots. Discord zeigt sie auf allen Servern gleich.

use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};

use serde::{Deserialize, Serialize};
use serenity::all::{ActivityData, Cache, ConnectionStage, OnlineStatus, ShardManager};
use tokio::time::Instant;

use super::shorten;
use crate::manager::Bot;

const MAX_LINES: usize = 10;
const MAX_TEXT: usize = 128;
/// Discord erlaubt fünf Änderungen in 20 Sekunden.
const TICK: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Visible {
    #[default]
    Online,
    Idle,
    Dnd,
    Invisible,
}

impl From<Visible> for OnlineStatus {
    fn from(status: Visible) -> Self {
        match status {
            Visible::Online => Self::Online,
            Visible::Idle => Self::Idle,
            Visible::Dnd => Self::DoNotDisturb,
            Visible::Invisible => Self::Invisible,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Playing,
    Listening,
    Watching,
    Competing,
    Custom,
    Streaming,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Line {
    kind: Kind,
    text: String,
    /// Nur beim Streamen, führt zu Twitch oder YouTube.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Presence {
    status: Visible,
    lines: Vec<Line>,
    /// Sekunden bis zur nächsten Zeile.
    every: u64,
    /// Während Musik läuft, steht der Titel statt der Zeilen da.
    song: bool,
}

impl Default for Presence {
    fn default() -> Self {
        Self {
            status: Visible::Online,
            lines: vec![Line {
                kind: Kind::Listening,
                text: "/help".into(),
                url: None,
            }],
            every: 60,
            song: false,
        }
    }
}

fn stream(url: &str) -> bool {
    let sites = ["twitch.tv/", "youtube.com/"];
    url.strip_prefix("https://").is_some_and(|rest| {
        let rest = rest.strip_prefix("www.").unwrap_or(rest);
        let path = sites.iter().find_map(|s| rest.strip_prefix(s));
        path.is_some_and(|p| !p.is_empty())
    }) && url.len() <= 300
        && !url.contains(|c: char| c.is_whitespace() || c.is_control())
}

impl Presence {
    /// Geprüfte Fassung einer Eingabe.
    pub fn checked(mut self) -> Result<Self, String> {
        if self.lines.len() > MAX_LINES {
            return Err(format!("Höchstens {MAX_LINES} Aktivitäten sind möglich."));
        }
        if !(15..=3600).contains(&self.every) {
            return Err("Der Wechsel muss zwischen 15 und 3600 Sekunden liegen.".into());
        }
        for line in &mut self.lines {
            line.text = line.text.trim().to_owned();
            let length = line.text.chars().count();
            if length == 0 || length > MAX_TEXT || line.text.contains(char::is_control) {
                return Err(format!(
                    "Jede Aktivität braucht einen Text mit 1 bis {MAX_TEXT} Zeichen."
                ));
            }
            line.url = line.url.take().filter(|_| line.kind == Kind::Streaming);
            if line.kind == Kind::Streaming && !line.url.as_deref().is_some_and(stream) {
                return Err(
                    "Zum Streamen gehört ein Link zu https://twitch.tv/ oder https://youtube.com/."
                        .into(),
                );
            }
        }
        Ok(self)
    }

    pub fn status(&self) -> OnlineStatus {
        self.status.into()
    }

    /// Was nach dieser Zeit zu sehen ist.
    fn current(&self, passed: Duration, song: Option<String>) -> Option<Line> {
        if let Some(text) = song.filter(|_| self.song) {
            return Some(Line {
                kind: Kind::Listening,
                text,
                url: None,
            });
        }
        let turn = passed.as_secs() / self.every.max(1);
        let index = turn.checked_rem(self.lines.len() as u64)?;
        self.lines.get(index as usize).cloned()
    }
}

/// Setzt die Platzhalter ein.
fn fill(text: &str, servers: usize, members: u64) -> String {
    let text = text
        .replace("{server}", &servers.to_string())
        .replace("{mitglieder}", &members.to_string());
    shorten(&text, MAX_TEXT)
}

fn activity(line: &Line) -> ActivityData {
    let text = line.text.as_str();
    match line.kind {
        Kind::Playing => ActivityData::playing(text),
        Kind::Listening => ActivityData::listening(text),
        Kind::Watching => ActivityData::watching(text),
        Kind::Competing => ActivityData::competing(text),
        Kind::Custom => ActivityData::custom(text),
        Kind::Streaming => line
            .url
            .as_deref()
            .and_then(|url| ActivityData::streaming(text, url).ok())
            .unwrap_or_else(|| ActivityData::playing(text)),
    }
}

/// Hält die Anzeige aktuell. `renew`: Eine neue Sitzung kennt sie noch nicht.
pub async fn run(
    shards: Arc<ShardManager>,
    cache: Arc<Cache>,
    bot: Arc<Bot>,
    renew: Arc<AtomicBool>,
) {
    let began = Instant::now();
    let mut sent = None;
    loop {
        tokio::time::sleep(TICK).await;
        if renew.swap(false, Ordering::Relaxed) {
            sent = None;
        }
        let presence = bot.presence();
        let song = bot.store().music.playing();
        let mut line = presence.current(began.elapsed(), song);
        if let Some(line) = &mut line {
            let guilds = cache.guilds();
            let count = |id: &_| cache.guild(*id).map_or(0, |g| g.member_count);
            line.text = fill(&line.text, guilds.len(), guilds.iter().map(count).sum());
        }
        let next = (presence.status, line);
        if sent.as_ref() == Some(&next) {
            continue;
        }
        let runners = shards.runners.lock().await;
        let ready = |stage| stage == ConnectionStage::Connected;
        if runners.is_empty() || !runners.values().all(|r| ready(r.stage)) {
            continue;
        }
        for runner in runners.values() {
            let activity = next.1.as_ref().map(activity);
            runner.runner_tx.set_presence(activity, presence.status());
        }
        sent = Some(next);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn parse(value: serde_json::Value) -> Result<Presence, String> {
        serde_json::from_value::<Presence>(value)
            .map_err(|e| e.to_string())?
            .checked()
    }

    fn with(lines: serde_json::Value) -> serde_json::Value {
        json!({"status": "dnd", "lines": lines, "every": 30, "song": true})
    }

    #[test]
    fn input_is_checked_and_cleaned() {
        let line = |kind: &str, text: &str, url: Option<&str>| json!([{"kind": kind, "text": text, "url": url}]);
        let ok = parse(with(line("custom", "  Hallo  ", Some("https://x.de")))).unwrap();
        assert_eq!(
            (ok.lines[0].text.as_str(), &ok.lines[0].url),
            ("Hallo", &None)
        );
        assert!(parse(with(json!([]))).is_ok());
        for url in [
            "https://twitch.tv/nova",
            "https://www.youtube.com/watch?v=1",
        ] {
            assert!(parse(with(line("streaming", "Live", Some(url)))).is_ok());
        }
        for bad in [
            line("streaming", "Live", None),
            line("streaming", "Live", Some("https://twitch.tv/")),
            line("streaming", "Live", Some("https://twitch.tv.evil.de/nova")),
            line("streaming", "Live", Some("http://twitch.tv/nova")),
            line("playing", " ", None),
            line("playing", &"a".repeat(129), None),
            line("fliegen", "hoch", None),
            json!(vec![json!({"kind": "playing", "text": "a"}); 11]),
        ] {
            assert!(parse(with(bad.clone())).is_err(), "{bad}");
        }
        for every in [14, 3601] {
            let value = json!({"status": "online", "lines": [], "every": every, "song": false});
            assert!(parse(value).is_err());
        }
    }

    #[test]
    fn lines_take_turns_and_music_comes_first() {
        let lines = json!([{"kind": "playing", "text": "A"}, {"kind": "watching", "text": "B"}]);
        let p = parse(with(lines)).unwrap();
        let text = |s, song: Option<&str>| {
            let line = p.current(Duration::from_secs(s), song.map(Into::into));
            line.unwrap().text
        };
        assert_eq!([0, 29, 30, 60].map(|s| text(s, None)), ["A", "A", "B", "A"]);
        assert_eq!(text(30, Some("Lied")), "Lied");
        let quiet = Presence {
            song: false,
            ..p.clone()
        };
        let line = quiet.current(Duration::ZERO, Some("Lied".into()));
        assert_eq!(line.unwrap().text, "A");
        let empty = Presence { lines: vec![], ..p };
        assert_eq!(empty.current(Duration::ZERO, None), None);
    }

    #[test]
    fn placeholders_are_filled_and_long_text_is_cut() {
        assert_eq!(fill("{mitglieder} auf {server}", 3, 1200), "1200 auf 3");
        assert_eq!(fill(&"ä".repeat(200), 0, 0).chars().count(), MAX_TEXT);
    }
}
