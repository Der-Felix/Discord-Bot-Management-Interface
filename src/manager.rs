//! Verwaltung der Bots: Lebenszyklus, Status und Neuverbindung.

use std::{
    collections::{BTreeMap, HashSet},
    panic::AssertUnwindSafe,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, MutexGuard, OnceLock, PoisonError,
    },
    time::{Duration, Instant},
};

use futures::{future::BoxFuture, FutureExt};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{json, Value};
use tokio::{sync::watch, task::JoinHandle};
use uuid::Uuid;

use crate::{
    configs::{self, History, Order, Outcome, Why},
    discord::{kit, presence::Presence, Store, StoreData},
    journal::{self, Journal, Level, Tally},
    metrics,
    secret::Secret,
    state::{self, Db, SavedBot},
};

pub const MODULES: [&str; 35] = [
    "ping",
    "music",
    "giveaway",
    "reaction",
    "rules",
    "moderation",
    "poll",
    "welcome",
    "automod",
    "logs",
    "protection",
    "tickets",
    "applications",
    "modmail",
    "custom",
    "backup",
    "levels",
    "community",
    "stats",
    "events",
    "voice",
    "economy",
    "games",
    "cards",
    "feeds",
    "translate",
    "ai",
    "adventure",
    "pets",
    "fishing",
    "channels",
    "temproles",
    "daily",
    "confess",
    "bump",
];
pub const MAX_NAME: usize = 64;
/// Passt in eine Discord-Embed-Beschreibung (Limit 4096).
pub const MAX_RULES: usize = 4000;
pub const MAX_BOTS: usize = 1000;
const STOP_TIMEOUT: Duration = Duration::from_secs(15);
pub(crate) const SAVE_EVERY: Duration = Duration::from_secs(2);
/// Jedes wievielte Mal auch die Protokolle an der Reihe sind.
const JOURNALS: usize = 5;
/// So viele Warnungen und Fehler zeigt die Uebersicht ueber alle Bots.
const MAX_TROUBLE: usize = 100;
/// So viele Eintraege jeder Art liefert die Seite „Aktivitaet“.
const MAX_ACTIVITY: usize = 1000;

/// Die neuesten Eintraege aus den Protokollen mehrerer Bots.
pub(crate) fn newest(mut all: Vec<Value>, most: usize) -> Vec<Value> {
    all.sort_by_key(|entry| std::cmp::Reverse(entry["at"].as_u64()));
    all.truncate(most);
    all
}
/// Was aus den Protokollen mehrerer Bots gefragt ist.
#[derive(Clone, Copy, Serialize, Deserialize)]
pub enum Wanted {
    /// Nur Warnungen und Fehler.
    Trouble,
    Everything,
}
impl Wanted {
    pub fn most(self) -> usize {
        match self {
            Self::Trouble => MAX_TROUBLE,
            Self::Everything => MAX_ACTIVITY,
        }
    }
}
/// So oft wird geprueft, ob die Sicherung fuer heute fehlt.
const BACKUP_CHECK: Duration = Duration::from_secs(600);

/// Fuehrt Arbeit an der Datenbank aus, ohne die Bots aufzuhalten.
pub(crate) async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, state::Error> {
    let done = tokio::task::spawn_blocking(work).await;
    done.map_err(|e| state::Error::Other(e.to_string()))
}

pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Starting,
    Online,
    Stopped,
    Error,
    Reconnecting,
}

/// Was die Messung der Verfuegbarkeit von einem Bot wissen muss.
#[derive(Clone, Debug)]
pub struct Watch {
    pub id: String,
    pub name: String,
    /// Soll laufen. Sonst hat ihn jemand absichtlich gestoppt.
    pub wanted: bool,
    pub status: Status,
    pub error: Option<String>,
    pub facts: Facts,
}

/// Was ein Bot auf der Statusseite ueber sich verraten kann, wenn sein Besitzer es will.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Facts {
    pub avatar: Option<String>,
    pub servers: Option<usize>,
    /// Mitglieder aller Server zusammen.
    pub members: Option<u64>,
    /// Seit wann die Verbindung steht.
    pub since: Option<u64>,
    pub latency: Option<u64>,
    /// Befehle seit dem Programmstart.
    pub commands: u64,
    pub modules: Vec<String>,
    pub invite: Option<String>,
    /// Titel, der gerade laeuft.
    pub song: Option<String>,
}

/// Ein Server, dessen Namen Discord gemeldet hat.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerView {
    /// Als Text: Discord-IDs sind fuer JavaScript-Zahlen zu gross.
    pub id: String,
    pub name: String,
    /// Nur wahr, solange der Bot verbunden ist und Discord den Server bereitstellt.
    pub available: bool,
}

/// Wie es dem Bot gerade geht, fuer die Kacheln der Uebersicht.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Pulse {
    /// Seit wann die Verbindung steht, in Sekunden seit 1970.
    pub since: Option<u64>,
    /// Laufzeit zu Discord in Millisekunden.
    pub latency: Option<u64>,
    #[serde(flatten)]
    pub tally: Tally,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BotView {
    pub id: String,
    pub name: String,
    pub modules: Vec<String>,
    pub rules: String,
    pub has_token: bool,
    pub has_ai_key: bool,
    pub servers: Vec<ServerView>,
    pub status: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub guilds: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub application_id: Option<String>,
    /// Adresse des Profilbilds bei Discord.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
    pub presence: Presence,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pulse: Option<Pulse>,
}

// Absichtlich kein `Debug`: enthaelt das Token im Klartext.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateBot {
    pub name: String,
    /// Fehlt bei einem Entwurf. Ein vorhandenes Feld muss ein Token enthalten.
    #[serde(default, deserialize_with = "present")]
    pub token: Option<String>,
    #[serde(default)]
    pub modules: Vec<String>,
    #[serde(default)]
    pub rules: String,
}

/// `null` ist kein fehlendes Feld und wird abgelehnt.
fn present<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    String::deserialize(d).map(Some)
}

// Absichtlich kein `Debug`, siehe `CreateBot`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetToken {
    pub token: String,
}

// Absichtlich kein `Debug`, siehe `CreateBot`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetAiKey {
    pub key: String,
}

/// Komplette neue Konfiguration. Ein Token waere hier ein Irrtum und wird abgelehnt.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateBot {
    pub name: String,
    pub modules: Vec<String>,
    pub rules: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ManagerError {
    Invalid(String),
    Conflict(String),
    /// Der Prozess mit diesem Bot antwortet gerade nicht.
    Unavailable(String),
    NotFound,
}

#[derive(Debug)]
struct Server {
    /// `None`, solange Discord nur die ID gemeldet hat.
    name: Option<String>,
    available: bool,
}

#[derive(Debug)]
pub struct Live {
    pub status: Status,
    pub error: Option<String>,
    pub username: Option<String>,
    pub guilds: Option<usize>,
    pub application_id: Option<String>,
    pub avatar: Option<String>,
    pub latency: Option<u64>,
    since: Option<u64>,
    /// Von Discord bestaetigte Nutzer-ID, der die uebrigen Daten gehoeren.
    user_id: Option<u64>,
    /// Bleibt nach dem Trennen als letzter bekannter Stand erhalten.
    servers: BTreeMap<u64, Server>,
    generation: u64,
}

impl Live {
    fn new(generation: u64) -> Self {
        Self {
            status: Status::Stopped,
            error: None,
            username: None,
            guilds: None,
            application_id: None,
            avatar: None,
            latency: None,
            since: None,
            user_id: None,
            servers: BTreeMap::new(),
            generation,
        }
    }

    /// Vollstaendige Serverliste einer neuen Verbindung. Ein Name steht nur bei
    /// Servern, die Discord schon bereitgestellt hat; sonst gilt der letzte bekannte.
    /// Grosse Bots haben mehrere Verbindungen, jede kennt nur ihren Teil der Server.
    pub fn guilds_ready(
        &mut self,
        (shard, shards): (u32, u32),
        all: impl IntoIterator<Item = (u64, Option<String>)>,
    ) {
        let own = |id: &u64| (id >> 22) % u64::from(shards.max(1)) == u64::from(shard);
        let (mut old, others) = std::mem::take(&mut self.servers)
            .into_iter()
            .partition::<BTreeMap<_, _>, _>(|(id, _)| own(id));
        self.servers = others;
        self.servers.extend(all.into_iter().map(|(id, name)| {
            let available = name.is_some();
            let name = name.or_else(|| old.remove(&id).and_then(|s| s.name));
            (id, Server { name, available })
        }));
        self.guilds = Some(self.servers.len());
    }

    pub fn guild_available(&mut self, id: u64, name: String) {
        let server = Server {
            name: Some(name),
            available: true,
        };
        self.servers.insert(id, server);
        self.guilds = Some(self.servers.len());
    }

    /// Stoerung bei Discord; der Bot ist weiter Mitglied.
    pub fn guild_unavailable(&mut self, id: u64) {
        let unknown = Server {
            name: None,
            available: false,
        };
        self.servers.entry(id).or_insert(unknown).available = false;
        self.guilds = Some(self.servers.len());
    }

    pub fn guild_renamed(&mut self, id: u64, name: String) {
        if let Some(server) = self.servers.get_mut(&id) {
            server.name = Some(name);
        }
    }

    pub fn guild_removed(&mut self, id: u64) {
        self.servers.remove(&id);
        self.guilds = Some(self.servers.len());
    }
}

struct Run {
    cancel: watch::Sender<bool>,
    task: JoinHandle<()>,
}

#[derive(Default)]
struct Ops {
    deleted: bool,
    run: Option<Run>,
}

impl Ops {
    fn is_running(&self) -> bool {
        self.run.as_ref().is_some_and(|r| !r.task.is_finished())
    }
}

/// Aenderbarer Teil eines Bots, immer geprueft und als Ganzes ersetzt.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Config {
    pub name: String,
    pub modules: Vec<String>,
    pub rules: String,
}

impl Config {
    pub(crate) fn parse(name: &str, modules: &[String], rules: &str) -> Result<Self, ManagerError> {
        let invalid = |m: String| Err(ManagerError::Invalid(m));
        let name = name.trim();
        if name.is_empty() || name.chars().count() > MAX_NAME || name.chars().any(char::is_control)
        {
            return invalid(format!(
                "Der Name muss 1 bis {MAX_NAME} Zeichen lang sein und darf keine Steuerzeichen enthalten."
            ));
        }
        if modules.iter().any(|m| !MODULES.contains(&m.as_str())) {
            return invalid(format!(
                "Unbekanntes Modul. Erlaubt sind: {}.",
                MODULES.join(", ")
            ));
        }
        let rules = rules.trim();
        if rules.chars().count() > MAX_RULES {
            return invalid(format!(
                "Die Regeln dürfen höchstens {MAX_RULES} Zeichen lang sein."
            ));
        }
        Ok(Self {
            name: name.to_owned(),
            // Feste Reihenfolge, ohne Duplikate.
            modules: MODULES
                .iter()
                .filter(|m| modules.iter().any(|r| r == *m))
                .map(|m| m.to_string())
                .collect(),
            rules: rules.to_owned(),
        })
    }
}

pub struct Bot {
    pub id: String,
    /// Fehlt bei einem Entwurf; aendert sich nur ohne Verbindung und unter der
    /// Sperre von `Manager::bots`, damit kein Token doppelt vergeben wird.
    token: Mutex<Option<Secret>>,
    /// API-Schluessel fuer den KI-Chat, jederzeit aenderbar.
    ai_key: Mutex<Option<Secret>>,
    /// Die Module aendern sich nur, waehrend keine Verbindung besteht (siehe
    /// `Manager::update`); Name und Regeln jederzeit.
    config: Mutex<Arc<Config>>,
    /// Die letzten Fassungen von `config`. Aendert sich nur unter dessen Sperre und endet immer
    /// mit der, die gerade gilt.
    history: Mutex<History>,
    /// Status und Aktivitaet, jederzeit aenderbar.
    presence: Mutex<Presence>,
    /// Daten der Module; ueberleben Stop/Start, Aenderungen und einen Neustart, nicht
    /// aber den Wechsel der Discord-Identitaet. Dabei wird der ganze Store ersetzt,
    /// sodass Nachzuegler des alten Laufs ins Leere schreiben.
    store: Mutex<Arc<Store>>,
    pub journal: Arc<Journal>,
    /// Zaehlt fuer die Messwerte, siehe `metrics.rs`.
    pub usage: metrics::Usage,
    live: Mutex<Live>,
    /// Soll laufen, auch nach einem Neustart des Programms.
    wanted: AtomicBool,
    /// Serialisiert Start/Stop/Aendern/Loeschen dieses Bots.
    ops: tokio::sync::Mutex<Ops>,
}

impl Bot {
    fn new(token: Option<Secret>, config: Config) -> Self {
        let mut history = History::default();
        configs::push(&mut history, &config, Why::New);
        Self {
            history: Mutex::new(history),
            id: Uuid::new_v4().to_string(),
            token: Mutex::new(token),
            ai_key: Mutex::default(),
            config: Mutex::new(Arc::new(config)),
            presence: Mutex::default(),
            store: Mutex::default(),
            journal: Arc::default(),
            usage: Default::default(),
            live: Mutex::new(Live::new(0)),
            wanted: AtomicBool::new(false),
            ops: Default::default(),
        }
    }

    fn save(&self) -> (SavedBot, Arc<Store>) {
        let (config, history) = {
            let config = lock(&self.config);
            (config.clone(), self.history())
        };
        // Token und Identitaet wechseln gemeinsam, siehe `Manager::set_token`.
        let token = lock(&self.token);
        let live = lock(&self.live);
        let saved = SavedBot {
            id: self.id.clone(),
            name: config.name.clone(),
            modules: config.modules.clone(),
            rules: config.rules.clone(),
            token: token.as_ref().and_then(Secret::seal),
            ai_key: self.ai_key().as_ref().and_then(Secret::seal),
            presence: self.presence(),
            user_id: live.user_id,
            running: self.wanted.load(Ordering::Relaxed),
            history,
        };
        (saved, self.store())
    }

    pub(crate) fn load(saved: SavedBot, store: StoreData) -> Result<Self, ManagerError> {
        let mut modules = saved.modules;
        modules.retain(|m| MODULES.contains(&m.as_str()));
        let config = Config::parse(&saved.name, &modules, &saved.rules)?;
        let token = saved.token.as_deref().and_then(Secret::unseal);
        let mut history = saved.history;
        configs::push(&mut history, &config, Why::Found);
        let mut bot = Self::new(token, config);
        bot.history = Mutex::new(history);
        bot.id = saved.id;
        bot.ai_key = Mutex::new(saved.ai_key.as_deref().and_then(Secret::unseal_key));
        bot.presence = Mutex::new(saved.presence);
        bot.store = Mutex::new(Arc::new(Store::load(store)));
        lock(&bot.live).user_id = saved.user_id;
        bot.wanted = AtomicBool::new(saved.running);
        Ok(bot)
    }

    /// Von Discord bestaetigte Nutzer- und Anwendungs-ID, sofern der Bot auf diesem
    /// Server ist.
    pub fn on_server(&self, guild: u64) -> Option<(u64, Option<u64>)> {
        let live = lock(&self.live);
        live.servers.get(&guild)?;
        let application = live.application_id.as_ref().and_then(|id| id.parse().ok());
        Some((live.user_id?, application))
    }

    #[cfg(test)]
    pub fn for_test(modules: &[&str]) -> Self {
        let modules: Vec<String> = modules.iter().map(|m| m.to_string()).collect();
        let token = Secret::parse(&format!("{0}.{0}.{0}", "a".repeat(20)));
        Self::new(token, Config::parse("Test", &modules, "").unwrap())
    }

    #[cfg(test)]
    pub fn live_for_test(&self, change: impl FnOnce(&mut Live)) {
        change(&mut lock(&self.live));
    }

    pub fn config(&self) -> Arc<Config> {
        lock(&self.config).clone()
    }

    pub fn history(&self) -> History {
        lock(&self.history).clone()
    }

    pub fn token(&self) -> Option<Secret> {
        lock(&self.token).clone()
    }

    pub fn ai_key(&self) -> Option<Secret> {
        lock(&self.ai_key).clone()
    }

    pub fn presence(&self) -> Presence {
        lock(&self.presence).clone()
    }

    pub fn set_presence(&self, presence: Presence) {
        *lock(&self.presence) = presence;
    }

    /// Neuer Name und neues Bild, falls das Token inzwischen nicht gewechselt hat.
    pub fn set_face(&self, user_id: u64, username: String, avatar: Option<String>) {
        let mut live = lock(&self.live);
        if live.user_id.is_none_or(|id| id == user_id) {
            live.username = Some(username);
            live.avatar = avatar;
        }
    }

    /// Fuer die Dauer eines Vorgangs festhalten, nicht mehrfach abfragen.
    pub fn store(&self) -> Arc<Store> {
        lock(&self.store).clone()
    }

    pub fn has(&self, module: &str) -> bool {
        self.config().modules.iter().any(|m| m == module)
    }

    pub fn view(&self) -> BotView {
        let config = self.config();
        let has_token = lock(&self.token).is_some();
        let has_ai_key = lock(&self.ai_key).is_some();
        let live = lock(&self.live);
        BotView {
            id: self.id.clone(),
            name: config.name.clone(),
            modules: config.modules.clone(),
            rules: config.rules.clone(),
            has_token,
            has_ai_key,
            servers: live
                .servers
                .iter()
                .filter_map(|(id, s)| {
                    Some(ServerView {
                        id: id.to_string(),
                        name: s.name.clone()?,
                        available: s.available && live.status == Status::Online,
                    })
                })
                .collect(),
            status: live.status,
            error: live.error.clone(),
            username: live.username.clone(),
            guilds: live.guilds,
            application_id: live.application_id.clone(),
            avatar: live.avatar.clone(),
            presence: self.presence(),
            pulse: Some(Pulse {
                since: live.since,
                latency: live.latency.filter(|_| live.status == Status::Online),
                tally: self.journal.tally(),
            }),
        }
    }

    /// Laufzeit zu Discord in Millisekunden, solange der Bot verbunden ist.
    pub(crate) fn latency(&self) -> Option<u64> {
        let live = lock(&self.live);
        live.latency.filter(|_| live.status == Status::Online)
    }

    fn facts(&self) -> Facts {
        let store = self.store();
        let (members, song) = (store.members(), store.song());
        let config = self.config();
        let live = lock(&self.live);
        let online = live.status == Status::Online;
        let app = live.application_id.as_deref();
        Facts {
            avatar: live.avatar.clone(),
            servers: live.guilds.filter(|_| online),
            since: live.since.filter(|_| online),
            latency: live.latency.filter(|_| online),
            commands: self.journal.tally().commands,
            modules: config.modules.clone(),
            invite: app.map(|app| crate::discord::invite(app, &config.modules)),
            members: members.filter(|_| online),
            song: song.filter(|_| online),
        }
    }

    /// Beginnt einen neuen Lauf; Updates aelterer Laeufe werden ab jetzt ignoriert.
    fn next_generation(&self, status: Status) -> u64 {
        let mut live = lock(&self.live);
        live.generation += 1;
        if live.status != status {
            let text = match status {
                Status::Starting => "Bot startet",
                _ => "Bot gestoppt",
            };
            self.journal.add(Level::Info, "", None, text);
        }
        live.status = status;
        live.error = None;
        live.guilds = None;
        live.since = None;
        live.latency = None;
        live.generation
    }

    /// Vergisst alles, was zur bisherigen Discord-Identitaet gehoert.
    fn forget_identity(&self, live: &mut Live) {
        *live = Live {
            status: live.status,
            ..Live::new(live.generation)
        };
        *lock(&self.store) = Arc::default();
    }
}

/// Ein Lauf eines Bots, wie ihn der Connector sieht.
#[derive(Clone)]
pub struct Session {
    pub bot: Arc<Bot>,
    generation: u64,
    cancel: watch::Receiver<bool>,
}

impl Session {
    pub fn update(&self, f: impl FnOnce(&mut Live)) {
        let mut live = lock(&self.bot.live);
        if live.generation != self.generation {
            return;
        }
        let (status, error) = (live.status, live.error.clone());
        f(&mut live);
        let journal = &self.bot.journal;
        if live.status != status {
            live.since = (live.status == Status::Online).then(kit::now);
            let text = match live.status {
                Status::Online => "Mit Discord verbunden",
                Status::Reconnecting => "Verbindung zu Discord unterbrochen, der Bot verbindet neu",
                Status::Starting => "Bot startet",
                Status::Stopped => "Bot gestoppt",
                Status::Error => "Bot angehalten",
            };
            journal.add(Level::Info, "", None, text);
        }
        if let Some(text) = live.error.as_deref().filter(|_| live.error != error) {
            let level = match live.status {
                Status::Error => Level::Error,
                _ => Level::Warn,
            };
            journal.add(level, "", None, text);
        }
    }

    /// Merkt sich die von Discord bestaetigte Nutzer-ID. Weicht sie von der
    /// bisherigen ab, werden deren Daten verworfen, bevor Module darauf zugreifen.
    pub fn identify(&self, user_id: u64) {
        self.update(|l| {
            if l.user_id.is_some_and(|old| old != user_id) {
                self.bot.forget_identity(l);
            }
            l.user_id = Some(user_id);
        });
    }

    pub fn is_cancelled(&self) -> bool {
        *self.cancel.borrow()
    }

    /// Kehrt zurueck, sobald der Bot gestoppt werden soll.
    pub async fn cancelled(&self) {
        let mut rx = self.cancel.clone();
        // Ein Fehler heisst: Sender weg, also ebenfalls Ende.
        let _ = rx.wait_for(|c| *c).await;
    }
}

pub enum Exit {
    /// Nicht behebbar ohne Eingriff, z. B. ungueltiges Token.
    Fatal(String),
    /// Voruebergehend; wird mit wachsender Wartezeit wiederholt.
    Retry(String),
}

/// Baut die Verbindung auf und laeuft, bis sie endet oder abgebrochen wird.
pub trait Connector: Send + Sync + 'static {
    fn run(&self, session: Session) -> BoxFuture<'static, Exit>;

    /// Fragen an Discord ohne stehende Verbindung.
    fn http(&self, token: &Secret) -> serenity::all::Http {
        serenity::all::Http::new(token.expose())
    }
}

/// Die Bots, die ein Arbeiter betreibt, siehe `fleet.rs`.
pub(crate) struct Part {
    pub number: usize,
    pub bots: Vec<String>,
}

pub struct Manager {
    bots: Arc<Mutex<Vec<Arc<Bot>>>>,
    connector: Arc<dyn Connector>,
    first_retry: Duration,
    /// Leer: nur im Arbeitsspeicher.
    db: OnceLock<Arc<Mutex<Db>>>,
    readings: metrics::Pending,
}

impl Manager {
    pub fn new(connector: Arc<dyn Connector>) -> Arc<Self> {
        Self::with_retry(connector, Duration::from_secs(5))
    }

    pub(crate) fn http(&self, token: &Secret) -> serenity::all::Http {
        self.connector.http(token)
    }

    pub fn with_retry(connector: Arc<dyn Connector>, first_retry: Duration) -> Arc<Self> {
        Arc::new(Self {
            bots: Default::default(),
            connector,
            first_retry,
            db: OnceLock::new(),
            readings: metrics::Pending::default(),
        })
    }

    /// Laedt den gespeicherten Stand und verbindet die Bots, die zuletzt liefen. Ab
    /// jetzt speichert `save` in diese Datenbank.
    pub async fn restore(&self, file: PathBuf) -> Result<(), state::Error> {
        let path = file.clone();
        let loaded = blocking(move || Db::open(&path)).await??;
        loaded.0.load_journal("", journal::program());
        self.take_over(loaded, file.with_extension("alt.db")).await
    }

    pub(crate) async fn restore_part(&self, file: PathBuf, part: Part) -> Result<(), state::Error> {
        let copy = file.with_extension(format!("alt{}.db", part.number));
        let loaded = blocking(move || Db::join(&file, &part.bots)).await??;
        self.take_over(loaded, copy).await
    }

    async fn take_over(
        &self,
        (db, saved): (Db, state::Loaded),
        copy: PathBuf,
    ) -> Result<(), state::Error> {
        let mut start = vec![];
        let mut incomplete = false;
        for (saved, store) in saved {
            let sealed = saved.token.is_some();
            let sealed_key = saved.ai_key.is_some();
            match Bot::load(saved, store) {
                Ok(bot) => {
                    let has_token = bot.token().is_some();
                    if sealed && !has_token {
                        incomplete = true;
                        tracing::warn!(bot = %bot.id, "Gespeichertes Token nicht lesbar, bitte neu eingeben");
                    }
                    if sealed_key && bot.ai_key().is_none() {
                        incomplete = true;
                        tracing::warn!(bot = %bot.id, "Gespeicherter API-Schlüssel nicht lesbar, bitte neu eingeben");
                    }
                    if has_token && bot.wanted.load(Ordering::Relaxed) {
                        start.push(bot.id.clone());
                    }
                    lock(&self.bots).push(Arc::new(bot));
                }
                Err(_) => incomplete = true,
            }
        }
        for bot in lock(&self.bots).iter() {
            db.load_journal(&bot.id, &bot.journal);
        }
        let db = Arc::new(Mutex::new(db));
        if incomplete {
            // Beim Speichern faellt das Unlesbare weg, deshalb bleibt eine Kopie.
            let db = db.clone();
            blocking(move || lock(&db).copy_to(&copy)).await??;
        }
        let _ = self.db.set(db);
        for bot in lock(&self.bots).iter() {
            journal::follow(bot);
        }
        for id in start {
            let _ = self.start(&id).await;
        }
        Ok(())
    }

    /// Schreibt alles, was sich seit dem letzten Mal geaendert hat. Danach liegt es auf
    /// der Platte. `false`: Das ging nicht, der naechste Aufruf versucht es wieder.
    pub async fn save(&self) -> bool {
        let Some(db) = self.db.get().cloned() else {
            return true;
        };
        let bots = self.bots.clone();
        // Erst sperren, dann lesen: So ueberschreibt nie ein aelterer Stand den neueren.
        let save = move || {
            let mut db = lock(&db);
            let bots = lock(&bots).clone();
            let (bots, stores): (Vec<_>, Vec<_>) = bots.iter().map(|b| b.save()).unzip();
            let changes: Result<Vec<_>, _> = stores.iter().map(|s| s.changes()).collect();
            let result = changes.map_err(state::Error::from).and_then(|changes| {
                let all: Vec<_> = bots.into_iter().zip(changes).collect();
                db.save(&all)
            });
            if result.is_err() {
                stores.iter().for_each(|s| s.save_again());
            }
            result
        };
        match blocking(save).await.and_then(|result| result) {
            Ok(_) => true,
            Err(e) => {
                tracing::warn!("Der Stand konnte nicht gespeichert werden: {e}");
                false
            }
        }
    }

    /// Schreibt die Protokolle der Bots, mit `program` auch das des Programms selbst. Sie
    /// sind weniger wichtig als die Einstellungen und halten deren Speichern nicht auf.
    pub async fn save_journals(&self, program: bool) {
        let Some(db) = self.db.get().cloned() else {
            return;
        };
        let bots = lock(&self.bots).clone().into_iter();
        let mut books: Vec<_> = bots.map(|b| (b.id.clone(), b.journal.clone())).collect();
        if program {
            books.push((String::new(), journal::program().clone()));
        }
        write_journals(db, books).await;
    }

    /// Speichert laufend und legt taeglich eine Sicherung an.
    pub async fn autosave(self: Arc<Self>) {
        if let Some(db) = self.db.get() {
            tokio::spawn(keep_backups(db.clone()));
        }
        tokio::spawn(self.clone().measure(metrics::MAIN));
        self.keep_saving(true).await;
    }

    /// Sammelt Messwerte, bis das Programm endet. `process`: siehe `metrics::SCHEMA`.
    pub(crate) async fn measure(self: Arc<Self>, process: i64) {
        if let Some(db) = self.db.get().cloned() {
            let readings = self.readings.clone();
            metrics::measure(db, move || lock(&self.bots).clone(), process, readings).await;
        }
    }

    /// Schreibt die Messwerte, die noch auf das naechste Speichern warten.
    pub async fn save_metrics(&self) {
        if let Some(db) = self.db.get().cloned() {
            let bots = lock(&self.bots).clone();
            metrics::finish(db, bots, &self.readings).await;
        }
    }

    pub(crate) async fn keep_saving(&self, program: bool) {
        loop {
            for _ in 0..JOURNALS {
                tokio::time::sleep(SAVE_EVERY).await;
                self.save().await;
            }
            self.save_journals(program).await;
        }
    }

    pub fn list(&self) -> Vec<BotView> {
        lock(&self.bots).iter().map(|b| b.view()).collect()
    }

    /// Die neuesten Warnungen und Fehler aller Bots oder nur dieser, das Neueste zuerst.
    pub fn notes(&self, own: Option<&HashSet<String>>, wanted: Wanted) -> Vec<Value> {
        let most = wanted.most();
        let bots = lock(&self.bots).clone().into_iter();
        let bots = bots.filter(|bot| own.is_none_or(|own| own.contains(&bot.id)));
        let all = bots.flat_map(|bot| {
            let mut found = match wanted {
                Wanted::Trouble => bot.journal.trouble(most),
                Wanted::Everything => bot.journal.entries(),
            };
            found.truncate(most);
            found.into_iter().map(move |entry| {
                let mut entry = json!(entry);
                entry["bot"] = json!(bot.id);
                entry
            })
        });
        newest(all.collect(), most)
    }

    pub fn watch(&self) -> Vec<Watch> {
        let bots = lock(&self.bots).clone().into_iter();
        let bots = bots.map(|bot| {
            let facts = bot.facts();
            let live = lock(&bot.live);
            Watch {
                facts,
                id: bot.id.clone(),
                name: bot.config().name.clone(),
                wanted: bot.wanted.load(Ordering::Relaxed),
                status: live.status,
                error: live.error.clone(),
            }
        });
        bots.collect()
    }

    pub(crate) fn uses(&self, token: &str) -> bool {
        let token = Secret::parse(token);
        token.is_some_and(|token| check_unused(&lock(&self.bots), &token, "").is_err())
    }

    pub(crate) fn get(&self, id: &str) -> Result<Arc<Bot>, ManagerError> {
        lock(&self.bots)
            .iter()
            .find(|b| b.id == id)
            .cloned()
            .ok_or(ManagerError::NotFound)
    }

    pub fn create(&self, req: CreateBot) -> Result<BotView, ManagerError> {
        let config = Config::parse(&req.name, &req.modules, &req.rules)?;
        let token = req.token.as_deref().map(parse_token).transpose()?;

        let bot = Arc::new(Bot::new(token, config));

        let mut bots = lock(&self.bots);
        if bots.len() >= MAX_BOTS {
            return Err(ManagerError::Conflict(format!(
                "Es sind höchstens {MAX_BOTS} Bots möglich."
            )));
        }
        if let Some(token) = bot.token() {
            check_unused(&bots, &token, &bot.id)?;
        }
        journal::follow(&bot);
        bots.push(bot.clone());
        Ok(bot.view())
    }

    /// Setzt oder ersetzt das Token eines nicht laufenden Bots; danach ist er gestoppt.
    /// Gehoert das neue Token zu einem anderen Discord-Bot, gehen Serverliste,
    /// Gewinnspiele und Reaktionsrollen nicht auf ihn ueber.
    pub async fn set_token(&self, id: &str, req: SetToken) -> Result<BotView, ManagerError> {
        let token = parse_token(&req.token)?;
        let bot = self.get(id)?;
        let mut ops = bot.ops.lock().await;
        if ops.deleted {
            return Err(ManagerError::NotFound);
        }
        // Im Status "error" kann der Lauf noch in den letzten Zuegen liegen.
        if ops.is_running() && lock(&bot.live).status != Status::Error {
            return Err(ManagerError::Conflict(
                "Der Bot läuft. Stoppe ihn, bevor du das Token änderst.".into(),
            ));
        }
        disconnect(&mut ops).await;
        bot.wanted.store(false, Ordering::Relaxed);

        let bots = lock(&self.bots);
        check_unused(&bots, &token, id)?;
        bot.next_generation(Status::Stopped);
        let mut current = lock(&bot.token);
        if !current.as_ref().is_some_and(|t| t.same_identity(&token)) {
            bot.forget_identity(&mut lock(&bot.live));
        }
        *current = Some(token);
        drop((current, bots));
        Ok(bot.view())
    }

    /// Setzt den API-Schluessel fuer den KI-Chat, ein leerer Text entfernt ihn.
    pub fn set_ai_key(&self, id: &str, req: SetAiKey) -> Result<BotView, ManagerError> {
        let bot = self.get(id)?;
        let key = match req.key.trim() {
            "" => None,
            key => Some(Secret::parse_key(key).ok_or_else(|| {
                ManagerError::Invalid("Das sieht nicht nach einem API-Schlüssel aus.".into())
            })?),
        };
        *lock(&bot.ai_key) = key;
        Ok(bot.view())
    }

    /// Ersetzt Name, Module und Regeln. Token, ID, Gewinnspiele und Reaktionsrollen
    /// bleiben. Aendern sich die Module eines laufenden Bots, wird er sauber getrennt
    /// und neu verbunden, weil Befehle und Intents daran haengen.
    pub async fn update(&self, id: &str, req: UpdateBot) -> Result<BotView, ManagerError> {
        let config = Config::parse(&req.name, &req.modules, &req.rules)?;
        let bot = self.get(id)?;
        let mut ops = bot.ops.lock().await;
        if ops.deleted {
            return Err(ManagerError::NotFound);
        }
        self.configure(&bot, &mut ops, config, Why::Edit).await;
        Ok(bot.view())
    }

    /// Wie `update`, aber nur, wenn genau das geschieht, was die Vorschau gezeigt hat.
    pub async fn reconfigure(&self, id: &str, order: Order) -> Result<Outcome, ManagerError> {
        let bot = self.get(id)?;
        let mut ops = bot.ops.lock().await;
        if ops.deleted {
            return Err(ManagerError::NotFound);
        }
        let status = lock(&bot.live).status;
        let plan = order.change.plan(&bot.config(), status)?;
        if plan.tag != order.tag {
            return Err(configs::outdated());
        }
        if plan.outcome.changed {
            self.configure(&bot, &mut ops, plan.after, order.why).await;
        }
        Ok(plan.outcome)
    }

    async fn configure(&self, bot: &Arc<Bot>, ops: &mut Ops, config: Config, why: Why) {
        let reconnect = ops.is_running() && bot.config().modules != config.modules;
        if reconnect {
            // Schon beim Trennen "starting", damit der Bot nicht kurz gestoppt aussieht.
            bot.next_generation(Status::Starting);
            disconnect(ops).await;
        }
        {
            let mut current = lock(&bot.config);
            configs::push(&mut lock(&bot.history), &config, why);
            *current = Arc::new(config);
        }
        if reconnect {
            self.launch(bot, ops);
        }
    }

    fn launch(&self, bot: &Arc<Bot>, ops: &mut Ops) {
        let generation = bot.next_generation(Status::Starting);
        let (cancel, rx) = watch::channel(false);
        let session = Session {
            bot: bot.clone(),
            generation,
            cancel: rx,
        };
        let task = tokio::spawn(supervise(self.connector.clone(), session, self.first_retry));
        ops.run = Some(Run { cancel, task });
    }

    /// Startet den Bot im Hintergrund. Laeuft er schon, passiert nichts.
    pub async fn start(&self, id: &str) -> Result<BotView, ManagerError> {
        let bot = self.get(id)?;
        let mut ops = bot.ops.lock().await;
        if ops.deleted {
            return Err(ManagerError::NotFound);
        }
        if bot.token().is_none() {
            return Err(ManagerError::Conflict(
                "Für diesen Bot ist noch kein Token hinterlegt. Füge es hinzu, bevor du ihn startest."
                    .into(),
            ));
        }
        bot.wanted.store(true, Ordering::Relaxed);
        if !ops.is_running() {
            self.launch(&bot, &mut ops);
        }
        Ok(bot.view())
    }

    /// Stoppt den Bot und wartet, bis die Verbindung getrennt ist.
    pub async fn stop(&self, id: &str) -> Result<BotView, ManagerError> {
        let bot = self.get(id)?;
        let mut ops = bot.ops.lock().await;
        if ops.deleted {
            return Err(ManagerError::NotFound);
        }
        bot.wanted.store(false, Ordering::Relaxed);
        halt(&bot, &mut ops).await;
        Ok(bot.view())
    }

    pub async fn delete(&self, id: &str) -> Result<(), ManagerError> {
        let bot = self.get(id)?;
        let mut ops = bot.ops.lock().await;
        if ops.deleted {
            return Err(ManagerError::NotFound);
        }
        halt(&bot, &mut ops).await;
        ops.deleted = true;
        lock(&self.bots).retain(|b| b.id != id);
        Ok(())
    }

    pub async fn stop_all(&self) {
        let bots = lock(&self.bots).clone();
        futures::future::join_all(bots.iter().map(|bot| async move {
            halt(bot, &mut *bot.ops.lock().await).await;
        }))
        .await;
    }
}

pub(crate) async fn write_journals(db: Arc<Mutex<Db>>, books: Vec<(String, Arc<Journal>)>) {
    if !books.iter().any(|(_, book)| book.has_changes()) {
        return;
    }
    let done = blocking(move || lock(&db).save_journals(&books)).await;
    if let Err(e) = done.and_then(|done| done) {
        tracing::warn!("Die Protokolle konnten nicht gespeichert werden: {e}");
    }
}

/// Legt taeglich eine Sicherung an.
pub(crate) async fn keep_backups(db: Arc<Mutex<Db>>) {
    loop {
        tokio::time::sleep(SAVE_EVERY).await;
        let db = db.clone();
        let backup = move || lock(&db).back_up(kit::now());
        if let Err(e) = blocking(backup).await.and_then(|result| result) {
            tracing::warn!("Die tägliche Sicherung ist fehlgeschlagen: {e}");
        }
        tokio::time::sleep(BACKUP_CHECK).await;
    }
}

fn parse_token(raw: &str) -> Result<Secret, ManagerError> {
    Secret::parse(raw)
        .ok_or_else(|| ManagerError::Invalid("Das Token hat kein gültiges Format.".into()))
}

/// `own_id`: Der Bot selbst darf sein Token behalten.
fn check_unused(bots: &[Arc<Bot>], token: &Secret, own_id: &str) -> Result<(), ManagerError> {
    let used = |b: &Arc<Bot>| b.id != own_id && lock(&b.token).as_ref() == Some(token);
    if bots.iter().any(used) {
        return Err(token_in_use());
    }
    Ok(())
}

pub(crate) fn token_in_use() -> ManagerError {
    ManagerError::Conflict("Dieses Token wird bereits von einem anderen Bot verwendet.".into())
}

async fn halt(bot: &Bot, ops: &mut Ops) {
    disconnect(ops).await;
    bot.next_generation(Status::Stopped);
}

/// Kehrt erst zurueck, wenn der Lauf wirklich beendet ist.
async fn disconnect(ops: &mut Ops) {
    if let Some(mut run) = ops.run.take() {
        let _ = run.cancel.send(true);
        if tokio::time::timeout(STOP_TIMEOUT, &mut run.task)
            .await
            .is_err()
        {
            run.task.abort();
            let _ = run.task.await;
        }
    }
}

async fn supervise(connector: Arc<dyn Connector>, session: Session, first_retry: Duration) {
    let mut wait = first_retry;
    loop {
        let began = Instant::now();
        let exit = AssertUnwindSafe(async { connector.run(session.clone()).await })
            .catch_unwind()
            .await
            .unwrap_or_else(|_| Exit::Fatal("Interner Fehler im Bot.".into()));
        if session.is_cancelled() {
            return;
        }
        match exit {
            Exit::Fatal(message) => {
                // Ins Protokoll kommt es mit dem Status.
                tracing::warn!(target: journal::OWN, bot = %session.bot.id, "Bot angehalten: {message}");
                session.update(|l| {
                    l.status = Status::Error;
                    l.error = Some(message);
                    l.guilds = None;
                });
                return;
            }
            Exit::Retry(message) => {
                tracing::warn!(target: journal::OWN, bot = %session.bot.id, "Verbindung verloren: {message}");
                session.update(|l| {
                    l.status = Status::Reconnecting;
                    l.error = Some(message);
                });
                if began.elapsed() > Duration::from_secs(60) {
                    wait = first_retry;
                }
                tokio::select! {
                    _ = session.cancelled() => return,
                    _ = tokio::time::sleep(wait) => {}
                }
                wait = (wait * 2).min(Duration::from_secs(120));
            }
        }
    }
}
