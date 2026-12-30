//! Ob es eine neuere Fassung des Programms gibt.
//!
//! Einmal am Tag fragt der Server bei GitHub nach der Nummer der neuesten Veroeffentlichung.
//! Er laedt und installiert nichts. Aus der Antwort gelten nur die Nummer und das Datum, die
//! Adresse baut das Programm selbst zusammen. Gibt es eine neuere, liest er dazu ihre
//! Aenderungsliste: nur als reinen Text, mit festen Grenzen und nur neuere Nummern.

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
const API: &str = "https://api.github.com/repos/Der-Felix/Discord-Bot-Management-Interface";
const KEY: &str = "release";
const DAY: u64 = 86_400;
/// So lange gilt eine Antwort, wenn jemand von Hand nachsieht.
const FRESH: u64 = 60;
const MAX_ANSWER: usize = 512 * 1024;
/// Grenzen fuer eine fremde Aenderungsliste.
const MAX_VERSIONS: usize = 20;
const MAX_ITEMS: usize = 40;
const MAX_TEXT: usize = 400;

/// Was der Server bei GitHub wissen will.
#[derive(Clone, Debug, PartialEq)]
pub enum Question {
    Latest,
    /// Die Aenderungsliste dieser Nummer.
    Changes(String),
}

/// Die Antwort von GitHub als Text. `None`: nicht erreichbar.
pub type Lookup = Arc<dyn Fn(Question) -> BoxFuture<'static, Option<String>> + Send + Sync>;

pub fn github() -> Lookup {
    let client = reqwest::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(10))
        .user_agent("discord-bmi")
        .build();
    Arc::new(move |question| {
        let client = client.as_ref().ok().cloned();
        async move {
            let client = client?;
            let ask = match question {
                Question::Latest => client.get(format!("{API}/releases/latest")),
                Question::Changes(version) => client
                    .get(format!("{API}/contents/CHANGELOG.md?ref=v{version}"))
                    .header("Accept", "application/vnd.github.raw+json"),
            };
            let mut answer = ask.send().await.ok()?.error_for_status().ok()?;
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
    /// Was die neueren Fassungen aendern.
    news: Vec<Change>,
}

impl Default for Saved {
    fn default() -> Self {
        Self {
            on: true,
            latest: None,
            day: None,
            checked: None,
            news: vec![],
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
    /// Was sich seit der laufenden Fassung geaendert hat, das Neueste zuerst.
    pub news: Vec<Change>,
    /// Wie das Programm hier eingerichtet ist: `docker`, `service` oder das Betriebssystem.
    pub setup: &'static str,
    /// Die passende Datei der Veroeffentlichung.
    pub file: String,
}

pub fn setup() -> &'static str {
    if std::env::var("DISCORD_BMI_SETUP").is_ok_and(|v| v == "docker") {
        return "docker";
    }
    let own = std::env::current_exe().unwrap_or_default();
    // Dorthin legt `install.sh` den Dienst.
    match own.starts_with("/opt/discord-bmi") {
        true => "service",
        false => std::env::consts::OS,
    }
}

fn file() -> String {
    let arch = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        other => other,
    };
    let end = if cfg!(windows) { "zip" } else { "tar.gz" };
    format!("discord-bmi-{}-{arch}.{end}", std::env::consts::OS)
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
    Some((format!("{a}.{b}.{c}"), day.and_then(plain_day)))
}

/// `2026-12-28`, sonst nichts.
fn plain_day(day: &str) -> Option<String> {
    let fits = day.len() == 10
        && day.bytes().enumerate().all(|(n, b)| match n {
            4 | 7 => b == b'-',
            _ => b.is_ascii_digit(),
        });
    fits.then(|| day.to_owned())
}

// Nur der lokale Stand und das Änderungsprotokoll dürfen einen RC enthalten.
// Die Abfrage bei GitHub akzeptiert weiterhin ausschließlich stabile Versionen.
fn candidate(text: &str) -> Option<([u32; 3], u32)> {
    let (version, suffix) = text.split_once("-rc.")?;
    if suffix.len() > 6 || suffix.starts_with('0') || !suffix.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((number(version)?, suffix.parse().ok()?))
}

fn is_newer(latest: &str, own: &str) -> bool {
    let Some(latest) = number(latest) else {
        return false;
    };
    match candidate(own) {
        Some((base, _)) => latest >= base,
        None => number(own).is_some_and(|own| latest > own),
    }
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
            // Nach dem Update steht hier noch der Stand von davor.
            news: match newer {
                Some(latest) => only_newer(saved.news, latest, OWN),
                None => vec![],
            },
            latest: saved.latest,
            day: saved.day,
            checked: saved.checked,
            setup: setup(),
            file: file(),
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
        let answer = (self.lookup)(Question::Latest).await;
        let Some((latest, day)) = answer.and_then(|text| read(&text)) else {
            return Ok(false);
        };
        if is_newer(&latest, OWN) {
            // Scheitert nur das, bleibt der Hinweis auf die neue Nummer.
            if let Some(text) = (self.lookup)(Question::Changes(latest.clone())).await {
                saved.news = only_newer(parse(&text), &latest, OWN);
            }
        } else {
            saved.news.clear();
        }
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
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Change {
    pub version: String,
    pub day: Option<String>,
    pub items: Vec<String>,
}

/// Die Aenderungen bis zu der Fassung, die hier laeuft.
pub fn changes() -> Vec<Change> {
    parse(include_str!("../CHANGELOG.md"))
}

/// Liest Ueberschriften wie `## 0.12.1 (2026-12-29)` und die Punkte darunter.
fn parse(text: &str) -> Vec<Change> {
    let mut all: Vec<Change> = vec![];
    // Was unter einer Ueberschrift ohne Nummer steht, gehoert zu keiner Fassung.
    let mut inside = false;
    for line in text.lines() {
        if let Some(title) = line.strip_prefix("## ") {
            let (version, day) = title.trim().split_once(' ').unwrap_or((title.trim(), ""));
            inside = (number(version).is_some() || candidate(version).is_some())
                && all.len() < MAX_VERSIONS;
            if inside {
                let day = day.trim().trim_matches(['(', ')']);
                all.push(Change {
                    version: version.trim_start_matches('v').to_owned(),
                    day: plain_day(day),
                    items: vec![],
                });
            }
        } else if let (true, Some(change), Some(item)) =
            (inside, all.last_mut(), line.strip_prefix("- "))
        {
            if change.items.len() < MAX_ITEMS {
                change.items.push(plain(item));
            }
        }
    }
    all
}

/// Reiner Text: Links ohne Ziel, keine Auszeichnung und nichts Unsichtbares.
fn plain(item: &str) -> String {
    let mut text = String::new();
    let mut rest = item;
    while let Some(start) = rest.find('[') {
        let (before, from) = rest.split_at(start);
        text.push_str(before);
        let link = from[1..].split_once("](").and_then(|(name, after)| {
            let (_, after) = after.split_once(')')?;
            (!name.contains('[')).then_some((name, after))
        });
        match link {
            Some((name, after)) => {
                text.push_str(name);
                rest = after;
            }
            None => {
                text.push('[');
                rest = &from[1..];
            }
        }
    }
    text.push_str(rest);
    let hidden = |c: char| {
        c.is_control()
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
    };
    let text = text.replace("**", "").replace('`', "");
    text.chars()
        .filter(|c| !hidden(*c))
        .take(MAX_TEXT)
        .collect()
}

/// Nur Fassungen nach `own` und bis `latest`.
fn only_newer(all: Vec<Change>, latest: &str, own: &str) -> Vec<Change> {
    let fits =
        |change: &Change| is_newer(&change.version, own) && !is_newer(&change.version, latest);
    all.into_iter().filter(fits).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidates_see_the_final_release_but_are_never_offered() {
        let rc = "1.0.0-rc.1";
        assert!(is_newer("1.0.0", rc));
        assert!(!is_newer("0.16.0", rc));
        assert!(!is_newer(rc, "0.16.0"));
        assert!(read(r#"{"tag_name":"v1.0.0-rc.1"}"#).is_none());
        assert_eq!(parse("## 1.0.0-rc.1 (2026-12-30)\n- Test")[0].version, rc);
        for bad in ["1.0.0-rc.", "1.0.0-rc.0", "1.0.0-rc.+1", "1.0.0-rc.1/b"] {
            assert!(candidate(bad).is_none());
        }
    }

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
        let list = Arc::new(Mutex::new(None::<String>));
        let told = list.clone();
        let lookup: Lookup = Arc::new(move |question| {
            let given = match question {
                Question::Latest => lock(&given).clone(),
                Question::Changes(version) => {
                    assert_eq!(version, "999.0.1");
                    lock(&told).clone()
                }
            };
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
        assert!(news.view().await.unwrap().news.is_empty());
        // Die Liste kommt beim nächsten Mal, wenn sie zuerst fehlte.
        let again = Saved {
            checked: Some(1),
            ..news.saved().await.unwrap()
        };
        news.keep(&again).await.unwrap();
        *lock(&list) = Some(format!(
            "## 1000.0.0\n- Zu neu\n## 999.0.1\n- Jetzt\n## 999.0.0\n- Davor\n## {OWN}\n- Alt"
        ));
        assert!(news.look().await.unwrap());
        let seen = news.view().await.unwrap().news;
        let seen: Vec<_> = seen.iter().map(|c| c.version.as_str()).collect();
        assert_eq!(seen, ["999.0.1", "999.0.0"]);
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
        assert_eq!(all[0].version, OWN, "CHANGELOG.md");
        assert!(all.iter().all(|c| !c.items.is_empty() && c.day.is_some()));
        let text = include_str!("../CHANGELOG.md");
        assert_eq!(all.len(), text.matches("\n## ").count(), "Grenze erreicht?");
        for item in all.iter().flat_map(|c| &c.items) {
            assert!(!item.contains("](") && !item.contains('`'), "{item}");
            assert!(item.chars().count() < MAX_TEXT, "{item}");
        }
    }

    #[test]
    fn a_foreign_list_becomes_plain_text() {
        let text = "# Titel\n- davor\n## 9.0.0 (2027-01-02)\r\n- Ein [Link](https://evil.example/?a=1) und `Code` **fett**\n\
            - <img src=x onerror=alert(1)>\u{202e}\u{7}\n- [offen\n## Sonst\n- fremd\n## v8.1.0 (morgen)\n- a [b [c](d)\n";
        let all = parse(text);
        let of = |version: &str, day: Option<&str>, items: &[&str]| Change {
            version: version.into(),
            day: day.map(str::to_owned),
            items: items.iter().map(|i| i.to_string()).collect(),
        };
        let first = [
            "Ein Link und Code fett",
            "<img src=x onerror=alert(1)>",
            "[offen",
        ];
        assert_eq!(all[0], of("9.0.0", Some("2027-01-02"), &first));
        assert_eq!(all[1], of("8.1.0", None, &["a [b c"]));
        assert_eq!(all.len(), 2);

        let long = format!("- {}\n", "ä".repeat(5000)).repeat(500);
        let huge: String = (0..500).map(|n| format!("## 9.0.{n}\n{long}")).collect();
        let all = parse(&huge);
        assert_eq!(all.len(), MAX_VERSIONS);
        assert!(all.iter().all(|c| c.items.len() == MAX_ITEMS));
        assert_eq!(all[0].items[0].chars().count(), MAX_TEXT);
    }

    #[tokio::test]
    #[ignore = "braucht Internet"]
    async fn github_names_a_version() {
        let ask = github();
        let text = ask(Question::Latest).await.expect("GitHub antwortet");
        let (latest, _) = read(&text).unwrap();
        let list = ask(Question::Changes(latest.clone())).await.unwrap();
        assert!(parse(&list).iter().any(|c| c.version == latest));
    }
}
