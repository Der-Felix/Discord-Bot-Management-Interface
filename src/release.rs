//! Ob es eine neuere Fassung des Programms gibt.
//!
//! Einmal am Tag fragt der Server bei GitHub nach der Nummer der neuesten Veroeffentlichung.
//! Er laedt und installiert nichts. Aus der Antwort gelten nur die Nummer und das Datum, die
//! Adresse baut das Programm selbst zusammen.

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use futures::{future::BoxFuture, FutureExt};
use rand::Rng;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    auth::{Auth, Denied},
    discord::kit::now,
    manager::lock,
};

pub const OWN: &str = env!("CARGO_PKG_VERSION");
const PROJECT: &str = "https://github.com/Der-Felix/Discord-Bot-Management-Interface";
const LATEST: &str =
    "https://api.github.com/repos/Der-Felix/Discord-Bot-Management-Interface/releases/latest";
const KEY: &str = "release";
const DAY: u64 = 86_400;
/// So lange gilt eine Antwort, wenn jemand von Hand nachsieht.
const FRESH: u64 = 60;
const MAX_ANSWER: usize = 512 * 1024;

/// Die Antwort von GitHub als Text. `None`: nicht erreichbar.
pub type Lookup = Arc<dyn Fn() -> BoxFuture<'static, Option<String>> + Send + Sync>;

pub fn github() -> Lookup {
    let client = reqwest::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(10))
        .user_agent("discord-bmi")
        .build();
    Arc::new(move || {
        let client = client.as_ref().ok().cloned();
        async move {
            let ask = client?.get(LATEST).send().await.ok()?;
            let mut answer = ask.error_for_status().ok()?;
            let mut all = vec![];
            while let Some(part) = answer.chunk().await.ok()? {
                all.extend_from_slice(&part);
                if all.len() > MAX_ANSWER {
                    return None;
                }
            }
            String::from_utf8(all).ok()
        }
        .boxed()
    })
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    on: bool,
    /// Die neueste Nummer, die GitHub genannt hat.
    latest: Option<String>,
    /// Tag der Veroeffentlichung, `2026-12-28`.
    day: Option<String>,
    checked: Option<u64>,
}

impl Default for Saved {
    fn default() -> Self {
        Self {
            on: true,
            latest: None,
            day: None,
            checked: None,
        }
    }
}

/// Was die Verwaltung zeigt.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct View {
    pub own: &'static str,
    /// Ob das Programm jeden Tag selbst nachsieht.
    pub on: bool,
    pub latest: Option<String>,
    pub day: Option<String>,
    pub checked: Option<u64>,
    /// Nur, wenn es eine neuere gibt.
    pub link: Option<String>,
}

/// Drei Zahlen, sonst nichts. Vorabfassungen zaehlen nicht.
fn number(text: &str) -> Option<[u32; 3]> {
    let text = text.strip_prefix('v').unwrap_or(text);
    let plain = |part: &str| {
        let fits = (1..=6).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit());
        fits.then(|| part.parse().ok())?
    };
    let parts: Option<Vec<u32>> = text.split('.').map(plain).collect();
    parts?.try_into().ok()
}

/// Nummer und Tag aus der Antwort von GitHub.
fn read(answer: &str) -> Option<(String, Option<String>)> {
    let answer: Value = serde_json::from_str(answer).ok()?;
    if answer["draft"] == true || answer["prerelease"] == true {
        return None;
    }
    let [a, b, c] = number(answer["tag_name"].as_str()?)?;
    let day = answer["published_at"].as_str().and_then(|at| at.get(..10));
    let is_day = |day: &&str| {
        let mut all = day.bytes().enumerate();
        all.all(|(n, b)| {
            if matches!(n, 4 | 7) {
                b == b'-'
            } else {
                b.is_ascii_digit()
            }
        })
    };
    Some((
        format!("{a}.{b}.{c}"),
        day.filter(is_day).map(str::to_owned),
    ))
}

fn is_newer(latest: &str, own: &str) -> bool {
    number(latest).is_some_and(|latest| Some(latest) > number(own))
}

pub struct News {
    auth: Arc<Auth>,
    lookup: Lookup,
    /// Die neuere Nummer, damit nicht jede Anfrage die Datenbank fragt.
    newer: Mutex<Option<String>>,
    asking: tokio::sync::Mutex<()>,
}

impl News {
    pub fn new(auth: Arc<Auth>, lookup: Lookup) -> Arc<Self> {
        Arc::new(Self {
            auth,
            lookup,
            newer: Mutex::default(),
            asking: Default::default(),
        })
    }

    /// Die Nummer, wenn es eine neuere gibt.
    pub fn newer(&self) -> Option<String> {
        lock(&self.newer).clone()
    }

    async fn saved(&self) -> Result<Saved, Denied> {
        Ok(self.auth.setting(KEY).await?.unwrap_or_default())
    }

    async fn keep(&self, saved: &Saved) -> Result<(), Denied> {
        self.auth.set_setting(KEY, Some(saved)).await?;
        self.note(saved);
        Ok(())
    }

    fn note(&self, saved: &Saved) {
        let newer = saved
            .latest
            .clone()
            .filter(|v| saved.on && is_newer(v, OWN));
        *lock(&self.newer) = newer;
    }

    pub async fn view(&self) -> Result<View, Denied> {
        let saved = self.saved().await?;
        let newer = saved.latest.as_ref().filter(|v| is_newer(v, OWN));
        Ok(View {
            own: OWN,
            link: newer.map(|v| format!("{PROJECT}/releases/tag/v{v}")),
            on: saved.on,
            latest: saved.latest,
            day: saved.day,
            checked: saved.checked,
        })
    }

    pub async fn turn(&self, on: bool) -> Result<(), Denied> {
        let _only = self.asking.lock().await;
        let saved = Saved {
            on,
            ..self.saved().await?
        };
        self.keep(&saved).await
    }

    /// Fragt nach. `false`: GitHub antwortet nicht, der alte Stand bleibt.
    pub async fn look(&self) -> Result<bool, Denied> {
        let _only = self.asking.lock().await;
        let mut saved = self.saved().await?;
        let now = now();
        if saved.checked.is_some_and(|at| now.abs_diff(at) < FRESH) {
            return Ok(true);
        }
        let Some((latest, day)) = (self.lookup)().await.and_then(|text| read(&text)) else {
            return Ok(false);
        };
        saved.latest = Some(latest);
        saved.day = day;
        saved.checked = Some(now);
        self.keep(&saved).await?;
        Ok(true)
    }

    pub async fn run(self: Arc<Self>) {
        match self.saved().await {
            Ok(saved) => self.note(&saved),
            Err(_) => return,
        }
        // Nicht alle Server der Welt zur selben Zeit.
        let start = rand::rng().random_range(60..600);
        tokio::time::sleep(Duration::from_secs(start)).await;
        let mut told = None;
        loop {
            if let Ok(saved) = self.saved().await {
                let age = saved.checked.map(|at| now().abs_diff(at));
                if saved.on && age.is_none_or(|age| age >= DAY) {
                    let _ = self.look().await;
                }
            }
            let newer = self.newer();
            if let Some(newer) = newer.as_ref().filter(|_| newer != told) {
                tracing::info!("Version {newer} ist erschienen, hier läuft {OWN}");
            }
            told = newer;
            tokio::time::sleep(Duration::from_secs(3600)).await;
        }
    }
}

/// Was sich in einer Fassung geaendert hat, aus `CHANGELOG.md`.
#[derive(Debug, PartialEq, Serialize)]
pub struct Change {
    pub version: &'static str,
    pub items: Vec<&'static str>,
}

pub fn changes() -> Vec<Change> {
    let mut all: Vec<Change> = vec![];
    for line in include_str!("../CHANGELOG.md").lines() {
        if let Some(version) = line.strip_prefix("## ") {
            all.push(Change {
                version,
                items: vec![],
            });
        } else if let (Some(change), Some(item)) = (all.last_mut(), line.strip_prefix("- ")) {
            change.items.push(item);
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_numbers_count() {
        assert_eq!(number("v1.2.3"), Some([1, 2, 3]));
        assert_eq!(number("0.12.0"), Some([0, 12, 0]));
        for bad in [
            "",
            "v",
            "1.2",
            "1.2.3.4",
            "1.2.3-rc1",
            "1..3",
            "+1.2.3",
            "v1.2.x",
            "1.2.9999999",
            "../../x",
            "1.2.3/../..",
            "vv1.2.3",
            " 1.2.3",
        ] {
            assert_eq!(number(bad), None, "{bad}");
        }
        for (latest, own, newer) in [
            ("0.12.0", "0.11.0", true),
            ("0.9.0", "0.12.0", false),
            ("1.0.0", "0.99.9", true),
            ("0.12.0", "0.12.0", false),
            ("x", "0.1.0", false),
        ] {
            assert_eq!(is_newer(latest, own), newer, "{latest} {own}");
        }
    }

    #[test]
    fn nothing_else_from_the_answer_is_used() {
        let good = r#"{"tag_name":"v9.1.0","published_at":"2026-12-28T10:00:00Z","html_url":"https://evil.example"}"#;
        assert_eq!(
            read(good),
            Some(("9.1.0".into(), Some("2026-12-28".into())))
        );
        let odd = r#"{"tag_name":"v9.1.0","published_at":"<script>alert(1)</script>"}"#;
        assert_eq!(read(odd), Some(("9.1.0".into(), None)));
        for bad in [
            "",
            "[]",
            r#"{"tag_name":"<b>"}"#,
            r#"{"tag_name":5}"#,
            r#"{"tag_name":"v9.1.0","draft":true}"#,
            r#"{"tag_name":"v9.1.0","prerelease":true}"#,
        ] {
            assert_eq!(read(bad), None, "{bad}");
        }
    }

    #[tokio::test]
    async fn a_new_version_is_noticed_until_it_is_turned_off() {
        let answer = Arc::new(Mutex::new(None::<String>));
        let given = answer.clone();
        let lookup: Lookup = Arc::new(move || {
            let given = lock(&given).clone();
            async move { given }.boxed()
        });
        let news = News::new(Arc::new(Auth::in_memory()), lookup);
        assert!(!news.look().await.unwrap());
        let view = news.view().await.unwrap();
        assert!(view.on && view.checked.is_none() && view.link.is_none());

        *lock(&answer) = Some(r#"{"tag_name":"v999.0.1"}"#.into());
        assert!(news.look().await.unwrap());
        assert_eq!(news.newer().as_deref(), Some("999.0.1"));
        let link = news.view().await.unwrap().link.unwrap();
        assert_eq!(link, format!("{PROJECT}/releases/tag/v999.0.1"));
        // Fällt GitHub aus, bleibt der Stand.
        *lock(&answer) = None;
        assert!(news.look().await.unwrap(), "gerade erst gefragt");
        news.turn(false).await.unwrap();
        assert_eq!(news.newer(), None);
        assert!(!news.view().await.unwrap().on);
    }

    #[test]
    fn the_list_of_changes_starts_with_this_version() {
        let all = changes();
        assert!(all[0].version.starts_with(OWN), "CHANGELOG.md");
        assert!(all.iter().all(|c| !c.items.is_empty()));
    }

    #[tokio::test]
    #[ignore = "braucht Internet"]
    async fn github_names_a_version() {
        let text = github()().await.expect("GitHub antwortet");
        assert!(read(&text).is_some());
    }
}
