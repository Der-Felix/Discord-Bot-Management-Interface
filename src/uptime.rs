//! Verfuegbarkeit der Bots: messen, bei Ausfaellen warnen und fuer die oeffentliche
//! Statusseite aufbereiten.
//!
//! Gemessen wird nur, solange ein Bot laufen soll. Wer ihn absichtlich stoppt, erzeugt
//! keinen Ausfall. Stand das Programm selbst still, zaehlt die Zeit als Ausfall.

pub mod extras;
pub mod feeds;
pub mod queues;

use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};

use axum::body::Bytes;
use futures::{
    future::{join_all, BoxFuture},
    FutureExt,
};
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{
    discord::kit::{berlin, now},
    fleet::Bots,
    manager::{lock, Status, Watch},
    secret::Secret,
    state,
    web::{Access, STATUS_PORT},
};

/// So oft wird gemessen.
const EVERY: Duration = Duration::from_secs(15);
/// Eine laengere Luecke heisst: Das Programm lief nicht.
const GAP: u64 = 90;
/// Kuerzere Aussetzer sind normale Neuverbindungen und kein Ausfall.
const SHORT: u64 = 120;
const DAYS: i64 = 90;
/// So lange stehen beendete Ausfaelle und Meldungen auf der Seite.
const RECENT: u64 = 14 * 86_400;
/// Danach lohnt sich eine verspaetete Warnung nicht mehr.
const LATE: u64 = 86_400;
const MAX_INCIDENTS: i64 = 50;
const MAX_TITLE: usize = 100;
const MAX_TEXT: usize = 1000;

/// `status.seen`: letzte Messung, 0 solange der Bot nicht laufen soll.
/// `outages.told`: 0 nichts gemeldet, 1 Beginn gemeldet, 2 fertig.
pub const SCHEMA: &str = "
CREATE TABLE status (
    bot TEXT PRIMARY KEY,
    shown INTEGER NOT NULL DEFAULT 0,
    hook TEXT,
    seen INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE TABLE uptime (
    bot TEXT NOT NULL,
    day INTEGER NOT NULL,
    up INTEGER NOT NULL,
    down INTEGER NOT NULL,
    PRIMARY KEY (bot, day)
) STRICT, WITHOUT ROWID;
CREATE TABLE outages (
    id INTEGER PRIMARY KEY,
    bot TEXT NOT NULL,
    started INTEGER NOT NULL,
    ended INTEGER,
    told INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE INDEX outages_of_bot ON outages (bot, started);
CREATE TABLE incidents (
    id INTEGER PRIMARY KEY,
    bot TEXT NOT NULL,
    kind TEXT NOT NULL,
    title TEXT NOT NULL,
    text TEXT NOT NULL,
    started INTEGER NOT NULL,
    ended INTEGER
) STRICT;
CREATE INDEX incidents_of_bot ON incidents (bot, started);
";

/// Neu in Fassung 6. `mailed` zaehlt wie `told`, nur fuer Briefe.
pub const SCHEMA_6: &str = "
ALTER TABLE outages ADD COLUMN mailed INTEGER NOT NULL DEFAULT 0;
UPDATE outages SET mailed = 2;
";

#[derive(Debug, PartialEq)]
pub enum Error {
    Invalid(String),
    /// Die Meldung gibt es nicht (mehr).
    Missing,
    Failed,
}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        tracing::error!("Die Verfügbarkeit lässt sich nicht speichern: {e}");
        Self::Failed
    }
}

type Result<T> = std::result::Result<T, Error>;

fn invalid<T>(text: impl Into<String>) -> Result<T> {
    Err(Error::Invalid(text.into()))
}

/// Warum eine Warnung nicht ankam.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Refused {
    /// Den Webhook gibt es nicht mehr.
    Gone,
    /// Voruebergehend, der naechste Versuch lohnt sich.
    Later,
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Gone => "Discord kennt diesen Webhook nicht mehr. Lege einen neuen an.",
            Self::Later => "Discord war gerade nicht erreichbar.",
        })
    }
}

/// Schickt einen Text an einen Webhook.
pub type Post = Arc<
    dyn Fn(Secret, String) -> BoxFuture<'static, std::result::Result<(), Refused>> + Send + Sync,
>;

/// Der echte Weg zu Discord.
pub fn discord() -> Post {
    let client = reqwest::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(10))
        .build();
    Arc::new(move |hook, text| {
        let client = client.as_ref().ok().cloned();
        async move {
            let body = json!({ "content": text, "allowed_mentions": { "parse": [] } });
            let sent = client
                .ok_or(Refused::Later)?
                .post(hook.expose())
                .header("content-type", "application/json")
                .body(body.to_string())
                .send()
                .await;
            // Die Fehlermeldung enthielte die geheime Adresse, deshalb bleibt sie hier.
            match sent.map_err(|_| Refused::Later)?.status().as_u16() {
                200..=299 => Ok(()),
                400 | 401 | 403 | 404 => Err(Refused::Gone),
                _ => Err(Refused::Later),
            }
        }
        .boxed()
    })
}

/// Nimmt nur Webhooks von Discord an. Sonst koennte jemand den Server beliebige
/// Adressen aufrufen lassen.
fn webhook(raw: &str) -> Option<Secret> {
    let url = reqwest::Url::parse(raw.trim()).ok()?;
    let own = [
        "discord.com",
        "discordapp.com",
        "ptb.discord.com",
        "canary.discord.com",
    ];
    if url.scheme() != "https" || url.port().is_some() || !own.contains(&url.host_str()?) {
        return None;
    }
    let mut parts: Vec<_> = url.path_segments()?.collect();
    if parts.get(1).is_some_and(|p| p.starts_with('v')) {
        parts.remove(1);
    }
    let ["api", "webhooks", id, token] = parts[..] else {
        return None;
    };
    let word = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_');
    let ok = !id.is_empty()
        && id.bytes().all(|b| b.is_ascii_digit())
        && token.len() >= 20
        && token.bytes().all(word);
    let url = format!("https://discord.com/api/webhooks/{id}/{token}");
    ok.then(|| Secret::parse_key(&url)).flatten()
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum State {
    Online,
    /// Verbindet sich, aber noch nicht lange genug fuer einen Ausfall.
    Connecting,
    Down,
    Stopped,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Issue,
    Maintenance,
}

#[derive(Debug, Serialize)]
struct Outage {
    started: i64,
    ended: Option<i64>,
}

#[derive(Debug, Serialize)]
struct Incident {
    id: i64,
    kind: String,
    title: String,
    text: String,
    started: i64,
    ended: Option<i64>,
}

/// Was Besucher der Statusseite und das Dashboard ueber einen Bot sehen.
#[derive(Debug, Serialize)]
pub struct Overview {
    state: State,
    /// Prozent ueber alle Tage, abgerundet.
    uptime: Option<f64>,
    /// Prozent je Tag, der heutige zuletzt. `null`: Der Bot sollte nicht laufen.
    days: Vec<Option<f64>>,
    outages: Vec<Outage>,
    incidents: Vec<Incident>,
}

#[derive(Serialize)]
struct Public<'a> {
    id: &'a str,
    name: &'a str,
    #[serde(flatten)]
    overview: Overview,
    #[serde(flatten)]
    told: extras::Told,
    /// Zugang zur Warteschlange, wenn sie fuer alle offen ist.
    #[serde(skip_serializing_if = "Option::is_none")]
    queue: Option<String>,
}

/// Dasselbe fuer das Dashboard, mit den Einstellungen.
#[derive(Debug, Serialize)]
pub struct Details {
    /// Steht auf der oeffentlichen Seite.
    shown: bool,
    #[serde(flatten)]
    choice: extras::Choice,
    /// Eine Warnung ist eingerichtet. Die Adresse selbst verlaesst den Server nie.
    hook: bool,
    hook_error: Option<String>,
    #[serde(flatten)]
    overview: Overview,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewIncident {
    pub kind: Kind,
    pub title: String,
    #[serde(default)]
    pub text: String,
}

pub struct Monitor {
    bots: Bots,
    db: Arc<Mutex<Connection>>,
    post: Post,
    /// Warum die letzte Warnung eines Bots nicht ankam.
    refused: Mutex<HashMap<String, Refused>>,
    /// Fertige Antwort fuer Besucher. Damit erreicht keine Anfrage von aussen die Datenbank.
    page: Mutex<Bytes>,
    /// Dasselbe fuer die eigenen Feeds.
    feeds: Mutex<feeds::Ready>,
    /// Profilbilder der Bots, die ihres zeigen.
    pictures: Mutex<extras::Pictures>,
    /// Gueltige Links zur Warteschlange.
    queues: Mutex<queues::Links>,
    /// Adresse der Seite, z. B. `https://status.example.org`.
    url: Mutex<Option<String>>,
    /// Schickt die Briefe. Ohne Konten gibt es keine.
    auth: OnceLock<Arc<Access>>,
}

/// Zustand eines Bots fuer die Ueberwachung.
pub struct Health {
    pub id: String,
    pub name: String,
    pub wanted: bool,
    pub online: bool,
    pub error: Option<String>,
    /// Sekunden seit dem Beginn des laufenden Ausfalls.
    pub down: Option<i64>,
    /// Prozent ueber alle Tage.
    pub uptime: Option<f64>,
}

impl Monitor {
    /// `url` ist die Adresse der Statusseite von aussen, falls es eine gibt.
    pub fn open(
        file: &Path,
        bots: impl Into<Bots>,
        post: Post,
        url: Option<String>,
    ) -> std::result::Result<Arc<Self>, state::Error> {
        Ok(Self::new(state::connect(file)?, bots.into(), post, url))
    }

    /// Nur fuer Tests: Alles endet mit dem Programm.
    pub fn in_memory(bots: impl Into<Bots>, post: Post) -> Arc<Self> {
        let db = Connection::open_in_memory().and_then(|db| {
            db.execute_batch(SCHEMA)?;
            db.execute_batch(SCHEMA_6)?;
            db.execute_batch(feeds::SCHEMA)?;
            db.execute_batch(extras::SCHEMA)?;
            db.execute_batch(queues::SCHEMA)?;
            Ok(db)
        });
        Self::new(
            db.expect("SQLite im Arbeitsspeicher"),
            bots.into(),
            post,
            None,
        )
    }

    fn new(db: Connection, bots: Bots, post: Post, url: Option<String>) -> Arc<Self> {
        Arc::new(Self {
            bots,
            db: Arc::new(Mutex::new(db)),
            post,
            refused: Mutex::default(),
            page: Mutex::new(Bytes::from_static(b"{\"at\":0,\"bots\":[],\"feeds\":[]}")),
            feeds: Mutex::default(),
            pictures: Mutex::default(),
            queues: Mutex::default(),
            url: Mutex::new(url),
            auth: OnceLock::new(),
        })
    }

    /// Ab jetzt gehen Ausfaelle auch als Brief hinaus.
    pub fn mail_through(&self, access: Arc<Access>) {
        let _ = self.auth.set(access);
    }

    pub async fn health(&self) -> Result<Vec<Health>> {
        let bots = self.bots.watch().await;
        let now = now();
        self.change(move |tx| {
            let mut all = vec![];
            for bot in bots {
                let seen = overview(tx, &bot, now)?;
                let query = "SELECT started FROM outages WHERE bot = ?1 AND ended IS NULL";
                let since: Option<i64> = tx.query_row(query, [&bot.id], |r| r.get(0)).optional()?;
                all.push(Health {
                    wanted: bot.wanted,
                    online: bot.status == Status::Online,
                    down: since.map(|since| now as i64 - since),
                    uptime: seen.uptime,
                    id: bot.id,
                    name: bot.name,
                    error: bot.error,
                });
            }
            Ok(all)
        })
        .await
    }

    pub fn bots(&self) -> &Bots {
        &self.bots
    }

    pub fn url(&self) -> Option<String> {
        lock(&self.url).clone()
    }

    pub fn move_to(&self, url: Option<String>) {
        *lock(&self.url) = url;
    }

    /// Adresse der Statusseite. Ohne eigene Domain gilt sie nur auf dem Geraet selbst.
    pub fn home(&self) -> String {
        match self.url() {
            Some(own) => own,
            None => format!("http://127.0.0.1:{STATUS_PORT}"),
        }
    }

    /// Bots, die auf der Statusseite stehen.
    pub async fn shown(&self) -> Result<Vec<(String, String)>> {
        let bots = self.bots.watch().await;
        let ids: Vec<String> = self
            .change(|tx| {
                let mut query = tx.prepare_cached("SELECT bot FROM status WHERE shown = 1")?;
                let all = query.query_map([], |r| r.get(0))?;
                Ok(all.collect::<rusqlite::Result<_>>()?)
            })
            .await?;
        let bots = bots.into_iter().filter(|bot| ids.contains(&bot.id));
        Ok(bots.map(|bot| (bot.id, bot.name)).collect())
    }

    /// Die fertige Antwort fuer Besucher.
    pub fn page(&self) -> Bytes {
        lock(&self.page).clone()
    }

    /// Ob ein Bot auf der Statusseite steht, ohne die Datenbank zu fragen.
    pub fn is_shown(&self, id: &str) -> bool {
        let known = |bots: &serde_json::Value| {
            bots.as_array()
                .is_some_and(|all| all.iter().any(|bot| bot["id"] == id))
        };
        let page = serde_json::from_slice::<serde_json::Value>(&self.page());
        page.is_ok_and(|page| known(&page["bots"]))
    }

    /// Alles oder nichts, und ohne die Bots aufzuhalten.
    async fn change<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Transaction) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let db = self.db.clone();
        let work = move || {
            let mut db = lock(&db);
            let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            let done = work(&tx)?;
            tx.commit()?;
            Ok(done)
        };
        let done = tokio::task::spawn_blocking(work).await;
        done.unwrap_or(Err(Error::Failed))
    }

    /// Misst, solange das Programm laeuft.
    pub async fn run(self: Arc<Self>) {
        loop {
            self.tick(now()).await;
            tokio::time::sleep(EVERY).await;
        }
    }

    /// Eine Messung samt Warnungen. Fehler stehen im Protokoll, die naechste Messung
    /// holt die Zeit nach.
    pub async fn tick(&self, now: u64) {
        let bots = Arc::new(self.bots.watch().await);
        let all = bots.clone();
        if self.change(move |tx| measure(tx, &all, now)).await.is_ok() {
            let _ = self.warn(bots.clone(), now).await;
            let _ = self.write(bots.clone(), now).await;
        }
        self.show_all(bots.clone(), now).await;
        if self.fetch_pictures(&bots).await {
            self.show_all(bots, now).await;
        }
    }

    /// Bereitet die Seite fuer Besucher neu auf.
    async fn refresh(&self, now: u64) {
        self.show_all(Arc::new(self.bots.watch().await), now).await;
    }

    async fn show_all(&self, bots: Arc<Vec<Watch>>, now: u64) {
        let home = self.home();
        let pictures: HashMap<_, _> = {
            let own = lock(&self.pictures);
            let paths = bots.iter().filter_map(|bot| {
                let path = extras::path(&own, &bot.id)?;
                Some((bot.id.clone(), path))
            });
            paths.collect()
        };
        let page = self.change(move |tx| {
            let feeds = feeds::ready(tx, &bots, &home)?;
            let queues = queues::all(tx, now)?;
            let mut all = vec![];
            for bot in bots.iter() {
                let shown = "SELECT shown FROM status WHERE bot = ?1";
                let shown = tx.query_row(shown, [&bot.id], |r| r.get(0)).optional()?;
                if shown == Some(true) {
                    all.push(Public {
                        id: &bot.id,
                        name: &bot.name,
                        overview: overview(tx, bot, now)?,
                        told: extras::told(
                            extras::chosen(tx, &bot.id)?,
                            &bot.facts,
                            pictures.get(&bot.id).cloned(),
                        ),
                        queue: queues::listed(&queues, &bot.id),
                    });
                }
            }
            let page = json!({ "at": now, "bots": all, "feeds": feeds.listed });
            Ok((page.to_string(), feeds, queues))
        });
        if let Ok((page, feeds, queues)) = page.await {
            *lock(&self.page) = page.into();
            *lock(&self.feeds) = feeds;
            *lock(&self.queues) = queues;
        }
    }

    /// Meldet Ausfaelle per Brief. Gemerkt wird das sofort, die Zustellung wiederholt sich
    /// bei Stoerungen von selbst.
    async fn write(&self, bots: Arc<Vec<Watch>>, now: u64) -> Result<()> {
        let Some(access) = self.auth.get() else {
            return Ok(());
        };
        let at = now as i64;
        let due = self.change(move |tx| {
            let mut query = tx.prepare_cached(
                "UPDATE outages SET mailed = iif(ended IS NULL, 1, 2)
                 WHERE mailed < iif(ended IS NULL, 1, 2) AND coalesce(ended, ?1) - started >= ?2
                 RETURNING bot, started, ended",
            )?;
            let all = query.query_map([at, SHORT as i64], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })?;
            let all: Vec<(String, i64, Option<i64>)> = all.collect::<rusqlite::Result<_>>()?;
            Ok(all)
        });
        for (id, started, ended) in due.await? {
            let Some(bot) = bots.iter().find(|b| b.id == id) else {
                continue;
            };
            let (subject, text) = match ended {
                None => {
                    let why = bot
                        .error
                        .as_deref()
                        .unwrap_or("Der Grund ist nicht bekannt.");
                    let time = length(at - started);
                    let text = format!("{} ist seit {time} nicht erreichbar.\n{why}", bot.name);
                    ("Bot nicht erreichbar", text)
                }
                // Wer absichtlich stoppt oder erst Tage spaeter startet, braucht keinen Brief.
                Some(ended) if !bot.wanted || at - ended > LATE as i64 => continue,
                Some(ended) => {
                    let time = length(ended - started);
                    let text = format!(
                        "{} ist wieder online. Der Ausfall dauerte {time}.",
                        bot.name
                    );
                    ("Bot wieder online", text)
                }
            };
            access.auth.report_outage(&id, subject, &text).await;
        }
        Ok(())
    }

    async fn warn(&self, bots: Arc<Vec<Watch>>, now: u64) -> Result<()> {
        let due = self.change(move |tx| due(tx, &bots, now)).await?;
        let sent = due.into_iter().map(|warning| async move {
            let Warning {
                outage,
                bot,
                hook,
                text,
                ended,
            } = warning;
            let sent = match Secret::unseal_key(&hook) {
                Some(hook) => (self.post)(hook, text).await,
                None => Err(Refused::Gone),
            };
            self.note(&bot, sent);
            let told = match sent {
                Ok(()) if !ended => 1,
                Ok(()) | Err(Refused::Gone) => 2,
                Err(Refused::Later) => return None,
            };
            Some((outage, told))
        });
        let sent = join_all(sent).await;
        self.change(move |tx| {
            for (outage, told) in sent.into_iter().flatten() {
                let query = "UPDATE outages SET told = ?2 WHERE id = ?1";
                tx.execute(query, [outage, told])?;
            }
            Ok(())
        })
        .await
    }

    fn note(&self, bot: &str, sent: std::result::Result<(), Refused>) {
        let mut refused = lock(&self.refused);
        match sent {
            Ok(()) => refused.remove(bot),
            Err(why) => {
                tracing::warn!(bot, "Warnung nicht zugestellt: {why}");
                refused.insert(bot.to_owned(), why)
            }
        };
    }

    async fn find(&self, bot: &str) -> Result<Watch> {
        let bots = self.bots.watch().await.into_iter();
        bots.into_iter().find(|b| b.id == bot).ok_or(Error::Missing)
    }

    pub async fn details(&self, bot: &str) -> Result<Details> {
        let hook_error = lock(&self.refused).get(bot).map(Refused::to_string);
        let bot = self.find(bot).await?;
        self.change(move |tx| {
            let query = "SELECT shown, hook IS NOT NULL FROM status WHERE bot = ?1";
            let found = tx.query_row(query, [&bot.id], |r| Ok((r.get(0)?, r.get(1)?)));
            let (shown, hook) = found.optional()?.unwrap_or_default();
            Ok(Details {
                shown,
                choice: extras::chosen(tx, &bot.id)?,
                hook,
                hook_error,
                overview: overview(tx, &bot, now())?,
            })
        })
        .await
    }

    /// Ob es auf der oeffentlichen Seite etwas zu sehen gibt.
    pub async fn has_public(&self) -> Result<bool> {
        self.change(|tx| {
            let mut query = tx.prepare_cached("SELECT 1 FROM status WHERE shown = 1")?;
            Ok(query.exists([])?)
        })
        .await
    }

    /// Eine leere Adresse schaltet die Warnung ab. Eine neue bekommt gleich eine
    /// Testnachricht und gilt nur, wenn die ankommt.
    pub async fn set_hook(&self, bot: &str, url: &str) -> Result<()> {
        let Watch { id, name, .. } = self.find(bot).await?;
        let sealed = match url.trim() {
            "" => None,
            url => {
                let Some(hook) = webhook(url) else {
                    return invalid(
                        "Das ist keine Webhook-Adresse von Discord. Sie beginnt mit \
                         https://discord.com/api/webhooks/.",
                    );
                };
                let Some(sealed) = hook.seal() else {
                    return invalid("Die Adresse lässt sich nicht verschlüsselt speichern.");
                };
                let text = format!(
                    "✅ Warnungen für **{}** kommen ab jetzt hier an.",
                    plain(&name)
                );
                if let Err(why) = (self.post)(hook, text).await {
                    return invalid(why.to_string());
                }
                Some(sealed)
            }
        };
        lock(&self.refused).remove(bot);
        self.change(move |tx| {
            let query = "INSERT INTO status (bot, hook) VALUES (?1, ?2)
                         ON CONFLICT DO UPDATE SET hook = ?2";
            tx.execute(query, params![id, sealed])?;
            Ok(())
        })
        .await
    }

    pub async fn add_incident(&self, bot: &str, new: NewIncident) -> Result<()> {
        let bot = self.find(bot).await?.id;
        let (title, text) = (new.title.trim().to_owned(), new.text.trim().to_owned());
        if title.is_empty() || title.chars().count() > MAX_TITLE {
            return invalid(format!("Der Titel braucht 1 bis {MAX_TITLE} Zeichen."));
        }
        if text.chars().count() > MAX_TEXT {
            return invalid(format!("Der Text darf höchstens {MAX_TEXT} Zeichen haben."));
        }
        let kind = match new.kind {
            Kind::Issue => "issue",
            Kind::Maintenance => "maintenance",
        };
        self.change(move |tx| {
            let query = "SELECT count(*) FROM incidents WHERE bot = ?1";
            let count: i64 = tx.query_row(query, [&bot], |r| r.get(0))?;
            if count >= MAX_INCIDENTS {
                return invalid("Es gibt schon zu viele Meldungen. Lösche zuerst alte.");
            }
            let query = "INSERT INTO incidents (bot, kind, title, text, started)
                         VALUES (?1, ?2, ?3, ?4, ?5)";
            tx.execute(query, params![bot, kind, title, text, now() as i64])?;
            Ok(())
        })
        .await?;
        self.refresh(now()).await;
        Ok(())
    }

    /// Beendet eine Meldung. Sie bleibt noch eine Weile sichtbar.
    pub async fn end_incident(&self, bot: &str, incident: i64) -> Result<()> {
        let query = "UPDATE incidents SET ended = unixepoch()
                     WHERE bot = ?1 AND id = ?2 AND ended IS NULL";
        self.edit(query, bot, incident).await
    }

    pub async fn remove_incident(&self, bot: &str, incident: i64) -> Result<()> {
        let query = "DELETE FROM incidents WHERE bot = ?1 AND id = ?2";
        self.edit(query, bot, incident).await
    }

    async fn edit(&self, query: &'static str, bot: &str, incident: i64) -> Result<()> {
        let bot = bot.to_owned();
        self.change(move |tx| match tx.execute(query, params![bot, incident])? {
            0 => Err(Error::Missing),
            _ => Ok(()),
        })
        .await?;
        self.refresh(now()).await;
        Ok(())
    }
}

/// Zaehlt die Zeit seit der letzten Messung und beginnt oder beendet Ausfaelle.
fn measure(tx: &Transaction, bots: &[Watch], now: u64) -> Result<()> {
    clean_up(tx, bots, now)?;
    let at = now as i64;
    for bot in bots {
        let query = "SELECT seen FROM status WHERE bot = ?1";
        let seen: Option<i64> = tx.query_row(query, [&bot.id], |r| r.get(0)).optional()?;
        let seen = seen.unwrap_or(0) as u64;
        let query = "SELECT id, started FROM outages WHERE bot = ?1 AND ended IS NULL";
        let open = tx.query_row(query, [&bot.id], |r| Ok((r.get(0)?, r.get(1)?)));
        let open: Option<(i64, i64)> = open.optional()?;
        if !bot.wanted {
            if let Some(open) = open {
                // Absichtlich gestoppt: Eine Entwarnung waere falsch.
                end(tx, open, at, true)?;
            }
            if seen > 0 {
                tx.execute("UPDATE status SET seen = 0 WHERE bot = ?1", [&bot.id])?;
            }
            continue;
        }
        let online = bot.status == Status::Online;
        let stood_still = seen > 0 && now.saturating_sub(seen) > GAP;
        if seen > 0 {
            for (day, seconds) in split(seen, now) {
                let (up, down) = match online && !stood_still {
                    true => (seconds, 0),
                    false => (0, seconds),
                };
                tx.execute(
                    "INSERT INTO uptime VALUES (?1, ?2, ?3, ?4)
                     ON CONFLICT DO UPDATE SET up = up + ?3, down = down + ?4",
                    params![bot.id, day, up, down],
                )?;
            }
        }
        let open = match open {
            None if stood_still || !online => {
                let start = if stood_still { seen as i64 } else { at };
                let query = "INSERT INTO outages (bot, started) VALUES (?1, ?2)";
                tx.execute(query, params![bot.id, start])?;
                Some((tx.last_insert_rowid(), start))
            }
            other => other,
        };
        if let (Some(open), true) = (open, online) {
            end(tx, open, at, false)?;
        }
        tx.execute(
            "INSERT INTO status (bot, seen) VALUES (?1, ?2) ON CONFLICT DO UPDATE SET seen = ?2",
            params![bot.id, at],
        )?;
    }
    Ok(())
}

/// Beendet einen Ausfall. Kurze Aussetzer verschwinden ganz.
fn end(tx: &Transaction, (id, started): (i64, i64), at: i64, quiet: bool) -> Result<()> {
    if at - started < SHORT as i64 {
        tx.execute("DELETE FROM outages WHERE id = ?1", [id])?;
    } else {
        let query = "UPDATE outages SET ended = ?2, told = iif(?3, 2, told) WHERE id = ?1";
        tx.execute(query, params![id, at, quiet])?;
    }
    Ok(())
}

/// Entfernt Altes und alles von geloeschten Bots.
fn clean_up(tx: &Transaction, bots: &[Watch], now: u64) -> Result<()> {
    let known: Vec<_> = bots.iter().map(|b| b.id.as_str()).collect();
    let known = json!(known).to_string();
    for table in ["status", "uptime", "outages", "incidents", "queues"] {
        let query =
            format!("DELETE FROM {table} WHERE bot NOT IN (SELECT value FROM json_each(?1))");
        tx.prepare_cached(&query)?.execute([&known])?;
    }
    let oldest = today(now) - DAYS;
    tx.execute("DELETE FROM uptime WHERE day <= ?1", [oldest])?;
    let oldest = now as i64 - DAYS * 86_400;
    tx.execute("DELETE FROM outages WHERE ended < ?1", [oldest])?;
    tx.execute("DELETE FROM incidents WHERE ended < ?1", [oldest])?;
    Ok(())
}

/// Der Kalendertag in Deutschland.
fn today(at: u64) -> i64 {
    (at as i64 + berlin(at)).div_euclid(86_400)
}

/// Verteilt eine Zeitspanne auf Tage. Laenger als die Anzeige reicht zaehlt nichts.
fn split(from: u64, to: u64) -> Vec<(i64, i64)> {
    let mut from = from.max(to.saturating_sub(DAYS as u64 * 86_400));
    let mut all = vec![];
    while from < to {
        let day = today(from);
        let midnight = ((day + 1) * 86_400 - berlin(from)) as u64;
        let end = midnight.clamp(from + 1, to);
        all.push((day, (end - from) as i64));
        from = end;
    }
    all
}

/// Abgerundet auf zwei Stellen, damit nur eine Zeit ganz ohne Ausfall 100 % zeigt.
fn percent(up: i64, down: i64) -> Option<f64> {
    let all = up + down;
    (all > 0).then(|| (up * 10_000 / all) as f64 / 100.0)
}

fn overview(tx: &Transaction, bot: &Watch, now: u64) -> Result<Overview> {
    let (at, recent) = (now as i64, now as i64 - RECENT as i64);
    let query = "SELECT started FROM outages WHERE bot = ?1 AND ended IS NULL";
    let since: Option<i64> = tx.query_row(query, [&bot.id], |r| r.get(0)).optional()?;
    let state = match (bot.wanted, bot.status) {
        (false, _) => State::Stopped,
        (_, Status::Online) => State::Online,
        _ if since.is_some_and(|s| at - s >= SHORT as i64) => State::Down,
        _ => State::Connecting,
    };

    let first = today(now) - DAYS + 1;
    let mut days = vec![None; DAYS as usize];
    let (mut up, mut down) = (0, 0);
    let mut query =
        tx.prepare_cached("SELECT day, up, down FROM uptime WHERE bot = ?1 AND day >= ?2")?;
    let mut rows = query.query(params![bot.id, first])?;
    while let Some(row) = rows.next()? {
        let (day, day_up, day_down): (i64, i64, i64) = (row.get(0)?, row.get(1)?, row.get(2)?);
        up += day_up;
        down += day_down;
        if let Some(entry) = days.get_mut((day - first) as usize) {
            *entry = percent(day_up, day_down);
        }
    }

    let mut query = tx.prepare_cached(
        "SELECT started, ended FROM outages WHERE bot = ?1
         AND coalesce(ended, ?2) - started >= ?3 AND coalesce(ended, ?2) > ?4
         ORDER BY started DESC LIMIT 20",
    )?;
    let outages = query.query_map(params![bot.id, at, SHORT as i64, recent], |r| {
        Ok(Outage {
            started: r.get(0)?,
            ended: r.get(1)?,
        })
    })?;
    let outages = outages.collect::<rusqlite::Result<_>>()?;

    let mut query = tx.prepare_cached(
        "SELECT id, kind, title, text, started, ended FROM incidents WHERE bot = ?1
         AND (ended IS NULL OR ended > ?2) ORDER BY ended IS NOT NULL, started DESC, id DESC",
    )?;
    let incidents = query.query_map(params![bot.id, recent], |r| {
        Ok(Incident {
            id: r.get(0)?,
            kind: r.get(1)?,
            title: r.get(2)?,
            text: r.get(3)?,
            started: r.get(4)?,
            ended: r.get(5)?,
        })
    })?;
    let incidents = incidents.collect::<rusqlite::Result<_>>()?;
    Ok(Overview {
        state,
        uptime: percent(up, down),
        days,
        outages,
        incidents,
    })
}

/// Eine faellige Nachricht an einen Webhook, die Adresse noch verschluesselt.
struct Warning {
    outage: i64,
    bot: String,
    hook: String,
    text: String,
    ended: bool,
}

fn due(tx: &Transaction, bots: &[Watch], now: u64) -> Result<Vec<Warning>> {
    let at = now as i64;
    // Ohne Webhook oder nach langer Zeit gibt es zu beendeten nichts mehr zu melden.
    tx.execute(
        "UPDATE outages SET told = 2 WHERE told < 2 AND ended IS NOT NULL AND (ended < ?1
         OR bot NOT IN (SELECT bot FROM status WHERE hook IS NOT NULL))",
        [at - LATE as i64],
    )?;
    let mut query = tx.prepare_cached(
        "SELECT o.id, o.bot, o.started, o.ended, o.told, s.hook
         FROM outages o JOIN status s ON s.bot = o.bot
         WHERE s.hook IS NOT NULL AND o.told < iif(o.ended IS NULL, 1, 2)
         AND coalesce(o.ended, ?1) - o.started >= ?2 ORDER BY o.id",
    )?;
    let mut rows = query.query([at, SHORT as i64])?;
    let mut all = vec![];
    while let Some(row) = rows.next()? {
        let (id, started, told): (String, i64, i64) = (row.get(1)?, row.get(2)?, row.get(4)?);
        let ended: Option<i64> = row.get(3)?;
        let Some(bot) = bots.iter().find(|b| b.id == id) else {
            continue;
        };
        let name = plain(&bot.name);
        let text = match ended {
            None => {
                let mut text = format!("🔴 **{name}** ist seit <t:{started}:t> nicht erreichbar.");
                if let Some(why) = &bot.error {
                    text += "\n";
                    text += why;
                }
                text
            }
            Some(ended) if told == 1 => format!(
                "🟢 **{name}** ist wieder online. Der Ausfall dauerte {}.",
                length(ended - started)
            ),
            Some(ended) => format!(
                "🟠 **{name}** war von <t:{started}:f> bis <t:{ended}:f> nicht erreichbar und ist \
                 wieder online."
            ),
        };
        all.push(Warning {
            outage: row.get(0)?,
            bot: id,
            hook: row.get(5)?,
            text,
            ended: ended.is_some(),
        });
    }
    Ok(all)
}

fn length(seconds: i64) -> String {
    let minutes = seconds / 60;
    match (minutes / 60, minutes % 60) {
        (0, 1) => "1 Minute".into(),
        (0, m) => format!("{m} Minuten"),
        (h, m) => format!("{h} Std. {m} Min."),
    }
}

/// Der Name ohne Zeichen, die Discord als Formatierung liest.
fn plain(name: &str) -> String {
    let format = ['*', '_', '~', '`', '|', '\\', '<', '>', '[', ']'];
    name.chars().filter(|c| !format.contains(c)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: u64 = 1_750_000_000;

    fn db() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        for schema in [SCHEMA, extras::SCHEMA, queues::SCHEMA] {
            db.execute_batch(schema).unwrap();
        }
        db
    }

    fn bot(status: Status, wanted: bool) -> Watch {
        Watch {
            id: "a".into(),
            name: "No*va".into(),
            wanted,
            status,
            error: None,
            facts: Default::default(),
        }
    }

    /// Misst mehrmals mit demselben Status und liefert die letzte Zeit.
    fn run(db: &mut Connection, bot: &Watch, from: u64, seconds: u64) -> u64 {
        let tx = db.transaction().unwrap();
        for at in (from..=from + seconds).step_by(15) {
            measure(&tx, std::slice::from_ref(bot), at).unwrap();
        }
        tx.commit().unwrap();
        from + seconds
    }

    fn view(db: &mut Connection, bot: &Watch, at: u64) -> Overview {
        overview(&db.transaction().unwrap(), bot, at).unwrap()
    }

    fn texts(db: &mut Connection, bot: &Watch, at: u64) -> Vec<String> {
        let tx = db.transaction().unwrap();
        let due = due(&tx, std::slice::from_ref(bot), at).unwrap();
        for w in &due {
            let told = if w.ended { 2 } else { 1 };
            let query = "UPDATE outages SET told = ?2 WHERE id = ?1";
            tx.execute(query, [w.outage, told]).unwrap();
        }
        tx.commit().unwrap();
        due.into_iter().map(|w| w.text).collect()
    }

    #[test]
    fn outages_are_measured_and_short_gaps_are_not() {
        let mut db = db();
        let (up, down) = (bot(Status::Online, true), bot(Status::Reconnecting, true));
        let at = run(&mut db, &up, START, 600);
        let short = run(&mut db, &down, at + 15, 60);
        let seen = view(&mut db, &down, short);
        assert_eq!((seen.state, seen.outages.len()), (State::Connecting, 0));
        let at = run(&mut db, &up, short + 15, 600);
        assert!(view(&mut db, &up, at).outages.is_empty());

        let at = run(&mut db, &down, at + 15, 300);
        let seen = view(&mut db, &down, at);
        assert_eq!((seen.state, seen.outages.len()), (State::Down, 1));
        assert_eq!(seen.outages[0].ended, None);
        let at = run(&mut db, &up, at + 15, 15);
        let seen = view(&mut db, &up, at);
        assert_eq!(seen.state, State::Online);
        assert_eq!(seen.outages[0].ended, Some(at as i64 - 15));
        let part = seen.uptime.unwrap();
        assert!((70.0..80.0).contains(&part), "{part}");
        assert_eq!(seen.days.len(), 90);
        assert_eq!(seen.days.iter().flatten().count(), 1);
    }

    #[test]
    fn stopping_on_purpose_is_no_outage_but_a_dead_program_is() {
        let mut db = db();
        let (up, off) = (bot(Status::Online, true), bot(Status::Stopped, false));
        let at = run(&mut db, &up, START, 60);
        let at = run(&mut db, &off, at + 15, 7200);
        let at = run(&mut db, &up, at + 15, 60);
        let seen = view(&mut db, &up, at);
        assert_eq!((seen.uptime, seen.outages.len()), (Some(100.0), 0));

        // Eine Stunde lang misst niemand.
        let back = run(&mut db, &up, at + 3600, 0);
        let seen = view(&mut db, &up, back);
        assert_eq!(seen.outages[0].started, at as i64);
        assert_eq!(seen.outages[0].ended, Some(back as i64));
        assert!(seen.uptime.unwrap() < 10.0);
    }

    #[test]
    fn warnings_come_once_and_only_with_a_webhook() {
        let mut db = db();
        let (up, mut down) = (bot(Status::Online, true), bot(Status::Error, true));
        down.error = Some("Discord lehnt das Token ab.".into());
        let at = run(&mut db, &down, START, 300);
        assert!(texts(&mut db, &down, at).is_empty());
        db.execute("UPDATE status SET hook = 'x'", []).unwrap();
        let all = texts(&mut db, &down, at);
        assert_eq!(all.len(), 1);
        assert!(all[0].starts_with("🔴 **Nova** ist seit"), "{all:?}");
        assert!(all[0].ends_with("Discord lehnt das Token ab."));
        assert!(texts(&mut db, &down, at).is_empty());
        let at = run(&mut db, &up, at + 15, 0);
        let all = texts(&mut db, &up, at);
        assert_eq!(
            all,
            ["🟢 **Nova** ist wieder online. Der Ausfall dauerte 5 Minuten."]
        );
        assert!(texts(&mut db, &up, at).is_empty());

        // Kam die erste nicht an, meldet eine einzige beides.
        let at = run(&mut db, &down, at + 15, 300);
        let at = run(&mut db, &up, at + 15, 0);
        let all = texts(&mut db, &up, at);
        assert!(all.len() == 1 && all[0].starts_with("🟠"), "{all:?}");

        // Wer selbst stoppt, bekommt keine Entwarnung.
        let at = run(&mut db, &down, at + 15, 300);
        assert_eq!(texts(&mut db, &down, at).len(), 1);
        let off = bot(Status::Stopped, false);
        let at = run(&mut db, &off, at + 15, 0);
        assert!(texts(&mut db, &off, at).is_empty());
    }

    #[test]
    fn everything_of_a_removed_bot_disappears() {
        let mut db = db();
        run(&mut db, &bot(Status::Error, true), START, 300);
        let tx = db.transaction().unwrap();
        measure(&tx, &[], START + 315).unwrap();
        for table in ["status", "uptime", "outages"] {
            let query = format!("SELECT count(*) FROM {table}");
            let count: i64 = tx.query_row(&query, [], |r| r.get(0)).unwrap();
            assert_eq!(count, 0, "{table}");
        }
    }

    #[test]
    fn time_is_split_at_midnight_in_germany() {
        // 15.6.2025, 22:00 UTC ist Mitternacht in Deutschland.
        let midnight = 1_750_024_800;
        let day = today(midnight);
        assert_eq!(
            split(midnight - 100, midnight + 50),
            [(day - 1, 100), (day, 50)]
        );
        // Auch ueber die Zeitumstellungen hinweg geht keine Sekunde verloren.
        let (from, to) = (1_742_000_000, 1_749_000_000);
        let all = split(from, to);
        assert_eq!(all.iter().map(|d| d.1).sum::<i64>(), (to - from) as i64);
        assert!(all.windows(2).all(|d| d[1].0 >= d[0].0));
        assert!(split(10, 10).is_empty() && split(20, 10).is_empty());
        assert_eq!(percent(99_999, 1), Some(99.99));
        assert_eq!((percent(5, 0), percent(0, 0)), (Some(100.0), None));
    }

    #[test]
    fn only_webhooks_of_discord_are_accepted() {
        let token = "a-B_3".repeat(12);
        let good = format!("https://discord.com/api/webhooks/123456/{token}");
        for url in [
            good.clone(),
            format!(" https://ptb.discord.com/api/v10/webhooks/123456/{token} "),
            format!("https://discordapp.com/api/webhooks/123456/{token}?wait=true"),
        ] {
            assert_eq!(webhook(&url).unwrap().expose(), good, "{url}");
        }
        for url in [
            "".into(),
            good.replace("https", "http"),
            good.replace("discord.com", "discord.com.example.org"),
            good.replace("discord.com", "discord.com@127.0.0.1"),
            good.replace("discord.com", "discord.com:8443"),
            good.replace("123456", "../../users"),
            good.replace("webhooks", "channels"),
            good.replace(&token, "kurz"),
            format!("{good}/github"),
        ] {
            assert!(webhook(&url).is_none(), "{url}");
        }
    }
}
