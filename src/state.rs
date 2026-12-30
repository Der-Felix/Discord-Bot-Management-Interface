//! Gespeicherter Stand aller Bots in einer SQLite-Datenbank.
//!
//! Die Bots arbeiten im Arbeitsspeicher, hierher kommt nur, was sich geaendert hat.
//! Jede Zeile von `data` ist JSON: der Rest eines Moduls auf einem Server oder, bei
//! allem, was mit den Mitgliedern waechst, ein einzelner Eintrag daraus.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::{self, OpenOptions},
    io,
    path::{Path, PathBuf},
    sync::{mpsc, Arc},
    time::Duration,
};

use rusqlite::{params, Connection, ErrorCode, OpenFlags, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{
    auth, configs,
    discord::{kit, presence::Presence, Changes, Part, Store, StoreData},
    journal::{self, Journal},
    metrics,
    uptime::{self, extras, feeds, queues},
};

const VERSION: i64 = 12;
/// So viele taegliche Sicherungen bleiben erhalten.
const BACKUPS: usize = 14;
/// So lange bleibt die Kopie von vor dem Update. Aufgeraeumt wird einmal am Tag, nach
/// spaetestens 14 Tagen ist sie also weg wie die anderen.
const KEPT: Duration = Duration::from_secs(13 * 86_400);

const SCHEMA: &str = "
CREATE TABLE bots (
    id TEXT PRIMARY KEY,
    position INTEGER NOT NULL,
    name TEXT NOT NULL,
    modules TEXT NOT NULL,
    rules TEXT NOT NULL,
    token TEXT,
    ai_key TEXT,
    presence TEXT NOT NULL,
    user_id INTEGER,
    running INTEGER NOT NULL
) STRICT;
CREATE TABLE data (
    bot TEXT NOT NULL REFERENCES bots (id) ON DELETE CASCADE,
    module TEXT NOT NULL,
    guild INTEGER NOT NULL,
    field TEXT NOT NULL,
    key TEXT NOT NULL,
    value TEXT NOT NULL,
    PRIMARY KEY (bot, module, guild, field, key)
) STRICT, WITHOUT ROWID;
";

/// Felder, die einzeln gespeichert werden, weil sie mit den Mitgliedern oder Tagen wachsen.
const SPLIT: [(&str, &[&str]); 17] = [
    ("custom", &["used"]),
    ("privacy", &["gone", "agreed"]),
    ("giveaways", &["all"]),
    ("levels", &["users"]),
    ("economy", &["users"]),
    ("cards", &["albums"]),
    ("games", &["quiz", "scores"]),
    ("cases", &["warnings"]),
    ("tickets", &["open"]),
    ("stats", &["days", "invited", "by"]),
    ("community", &["starred", "birthdays", "ideas", "away"]),
    ("adventure", &["heroes"]),
    ("pets", &["pets"]),
    ("fishing", &["anglers"]),
    ("temproles", &["all"]),
    ("bump", &["counts"]),
    ("shelves", &["people"]),
];

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SavedBot {
    pub id: String,
    pub name: String,
    pub modules: Vec<String>,
    pub rules: String,
    /// Verschluesselt (siehe `secret.rs`), nie im Klartext.
    pub token: Option<String>,
    /// API-Schluessel fuer den KI-Chat, genauso verschluesselt.
    #[serde(default)]
    pub ai_key: Option<String>,
    #[serde(default)]
    pub presence: Presence,
    /// Von Discord bestaetigte Nutzer-ID, der die Daten gehoeren.
    #[serde(default)]
    pub user_id: Option<u64>,
    /// Beim naechsten Programmstart wieder verbinden.
    #[serde(default)]
    pub running: bool,
    /// Fruehere Namen, Module und Regeln.
    #[serde(skip)]
    pub history: configs::History,
}

/// Bis 0.2 lag alles in einer JSON-Datei.
#[derive(Default, Deserialize)]
struct Legacy {
    bots: Vec<LegacyBot>,
}

#[derive(Deserialize)]
struct LegacyBot {
    #[serde(flatten)]
    bot: SavedBot,
    #[serde(default)]
    store: StoreData,
}

/// `DISCORD_BMI_STATE` oder `discord-bmi.db` im Arbeitsordner. Zeigt die Variable noch
/// auf eine JSON-Datei, liegt die Datenbank daneben.
pub fn path() -> PathBuf {
    let file = std::env::var_os("DISCORD_BMI_STATE")
        .map_or_else(|| PathBuf::from("discord-bmi.db"), PathBuf::from);
    match file.extension() {
        Some(end) if end == "json" => file.with_extension("db"),
        _ => file,
    }
}

/// Eine JSON-Datei aus der Zeit vor der Datenbank, bis 0.1 hieß sie `botdeck.json`.
fn legacy(file: &Path, end: &str) -> Option<PathBuf> {
    let old = file.with_file_name("botdeck").with_extension(end);
    [file.with_extension(end), old]
        .into_iter()
        .find(|f| f.exists())
}

/// `DISCORD_BMI_KEY_FILE` oder dieselbe Datei wie der Stand mit der Endung `.key`. Unter Windows ungenutzt.
pub fn key_path() -> PathBuf {
    let own = || legacy(&path(), "key").unwrap_or_else(|| path().with_extension("key"));
    std::env::var_os("DISCORD_BMI_KEY_FILE").map_or_else(own, PathBuf::from)
}

fn beside(file: &Path, suffix: &str) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

#[derive(Debug)]
pub enum Error {
    /// Der Inhalt ist beschaedigt.
    Broken(String),
    /// Kein Zugriff, kein Platz, neuere Fassung: Die Datei selbst ist in Ordnung.
    Other(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (Self::Broken(text) | Self::Other(text)) = self;
        f.write_str(text)
    }
}

impl std::error::Error for Error {}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        use rusqlite::Error::{
            FromSqlConversionFailure, IntegralValueOutOfRange, InvalidColumnType,
        };
        let broken = matches!(
            e.sqlite_error_code(),
            Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase)
        ) || matches!(
            e,
            FromSqlConversionFailure(..) | IntegralValueOutOfRange(..) | InvalidColumnType(..)
        );
        match broken {
            true => Self::Broken(e.to_string()),
            false => Self::Other(e.to_string()),
        }
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Self::Broken(e.to_string())
    }
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Self::Other(e.to_string())
    }
}

type Result<T> = std::result::Result<T, Error>;

/// Ein Bot, wie er in der Datenbank steht.
pub type Loaded = Vec<(SavedBot, StoreData)>;

pub struct Db {
    file: PathBuf,
    conn: Connection,
    /// Die eigenen Bots, wie sie auf der Platte stehen. Andere Prozesse haben andere.
    known: Known,
}

type Known = HashMap<String, SavedBot>;

impl Db {
    /// Oeffnet die Datenbank oder legt sie an. Eine beschaedigte wird beiseitegelegt und
    /// durch die neueste brauchbare Sicherung ersetzt.
    pub fn open(file: &Path) -> Result<(Self, Loaded)> {
        let broken = match Self::try_open(file) {
            Err(Error::Broken(e)) => e,
            other => return other,
        };
        let aside = format!(".defekt-{}", uuid::Uuid::new_v4());
        move_away(file, &aside)?;
        tracing::error!(
            "Die Datenbank ist beschädigt ({broken}) und liegt jetzt in {:?}",
            beside(file, &aside)
        );
        for backup in backups(file).into_iter().rev() {
            fs::copy(&backup, file)?;
            match Self::try_open(file) {
                Ok(done) => {
                    tracing::warn!("Der Stand kommt aus der Sicherung {backup:?}");
                    return Ok(done);
                }
                Err(Error::Broken(e)) => {
                    tracing::error!("Sicherung {backup:?} ist beschädigt: {e}")
                }
                // Platzmangel oder eine neuere Fassung machen die Kopie nicht kaputt.
                // Nie einen brauchbaren Stand durch eine leere Datenbank ersetzen.
                Err(e) => return Err(e),
            }
            for end in ["", "-wal", "-shm"] {
                let _ = fs::remove_file(beside(file, end));
            }
        }
        Self::try_open(file)
    }

    fn try_open(file: &Path) -> Result<(Self, Loaded)> {
        private(file)?;
        let mut conn = connect(file)?;
        check(&conn)?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        match version {
            0 => create(&mut conn, file)?,
            // Neu in 2: die Anmeldung. Neu in 3: mehrere Konten. Neu in 4: Verfuegbarkeit.
            // Neu in 5: der zweite Faktor. Neu in 6: Gruppen, Passkeys und Post.
            // Neu in 7: die Anmeldung mit Discord. Neu in 8: Datenschutz.
            // Neu in 9: eigene Einstellungen je Konto, eigene Feeds und bleibende Protokolle.
            // Neu in 10: mehr Angaben auf der Statusseite und Links zur Warteschlange.
            // Neu in 11: Messwerte und Konfigurationsverlauf.
            // Neu in 12: Mehrere DJ-Rollen und Rechte in den gespeicherten Musikdaten.
            // Aeltere Fassungen wuerden die Regeln ignorieren und alle zum DJ machen.
            1..VERSION => {
                // Ohne Kopie gaebe es nach dem Umbau keinen Weg zur alten Fassung zurueck.
                let copy = keep(&conn, file).map_err(|e| {
                    Error::Other(format!(
                        "Update abgebrochen. Die Sicherung vor dem Update ist fehlgeschlagen: {e}"
                    ))
                })?;
                tracing::info!("Stand vor dem Update: {copy:?}");
                let tx = conn.transaction()?;
                match version {
                    1 => tx.execute_batch(auth::SCHEMA)?,
                    2 => auth::migrate(&tx)?,
                    _ => {}
                }
                if version < 4 {
                    tx.execute_batch(uptime::SCHEMA)?;
                }
                if version < 5 {
                    tx.execute_batch(auth::second::SCHEMA)?;
                }
                if version < 6 {
                    tx.execute_batch(auth::SCHEMA_6)?;
                    tx.execute_batch(uptime::SCHEMA_6)?;
                }
                if version < 7 {
                    tx.execute_batch(auth::SCHEMA_7)?;
                }
                if version < 8 {
                    tx.execute_batch(auth::SCHEMA_8)?;
                }
                if version < 9 {
                    tx.execute_batch(auth::SCHEMA_9)?;
                    tx.execute_batch(feeds::SCHEMA)?;
                    tx.execute_batch(journal::SCHEMA)?;
                }
                if version < 10 {
                    tx.execute_batch(extras::SCHEMA)?;
                    tx.execute_batch(queues::SCHEMA)?;
                }
                if version < 11 {
                    tx.execute_batch(metrics::SCHEMA)?;
                    tx.execute_batch(configs::SCHEMA)?;
                }
                tx.pragma_update(None, "user_version", VERSION)?;
                tx.commit()?;
            }
            VERSION => {}
            _ => {
                return Err(Error::Other(
                    "Eine neuere Version des Programms hat sie angelegt.".into(),
                ))
            }
        }
        // Protokolle von Bots, die es nicht mehr gibt.
        conn.execute(
            "DELETE FROM journal WHERE bot <> '' AND bot NOT IN (SELECT id FROM bots)",
            [],
        )?;
        let bots = saved(&conn)?;
        Self::with(file, conn, bots)
    }

    /// Fuer einen Prozess, der nur einen Teil der Bots betreibt. Angelegt, geprueft und
    /// gesichert hat die Datenbank schon der Hauptprozess.
    pub fn join(file: &Path, own: &[String]) -> Result<(Self, Loaded)> {
        let conn = connect(file)?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version != VERSION {
            return Err(Error::Other("Sie gehört zu einer anderen Version.".into()));
        }
        let own: HashSet<_> = own.iter().collect();
        let mut bots = saved(&conn)?;
        bots.retain(|bot| own.contains(&bot.id));
        Self::with(file, conn, bots)
    }

    fn with(file: &Path, conn: Connection, bots: Vec<SavedBot>) -> Result<(Self, Loaded)> {
        let db = Self {
            file: file.to_owned(),
            known: bots.iter().map(|b| (b.id.clone(), b.clone())).collect(),
            conn,
        };
        let loaded = bots.into_iter().map(|bot| {
            let store = db.load(&bot.id)?;
            Ok((bot, store))
        });
        let loaded = loaded.collect::<Result<_>>()?;
        Ok((db, loaded))
    }

    fn load(&self, bot: &str) -> Result<StoreData> {
        let mut parts = Parts::new();
        let mut query = self.conn.prepare_cached(
            "SELECT module, guild, field, key, value FROM data WHERE bot = ?1
             ORDER BY module, guild, field, key",
        )?;
        let mut rows = query.query([bot])?;
        while let Some(row) = rows.next()? {
            let module: String = row.get(0)?;
            let (field, key): (String, String) = (row.get(2)?, row.get(3)?);
            let value =
                serde_json::from_str(row.get_ref(4)?.as_str().map_err(rusqlite::Error::from)?)?;
            let guild = row.get::<_, i64>(1)? as u64;
            let part = parts.entry((module, guild));
            let part = part.or_insert_with(|| Value::Object(Map::new()));
            if field.is_empty() {
                // Der Rest kommt vor den einzelnen Eintraegen, die Zeilen sind sortiert.
                *part = value;
            } else if let Some(part) = part.as_object_mut() {
                let field = part.entry(field).or_insert_with(|| Map::new().into());
                if let Some(field) = field.as_object_mut() {
                    field.insert(key, value);
                }
            }
        }
        Ok(StoreData::from_parts(parts)?)
    }

    /// Bringt die Datenbank in einem Schritt auf den Stand der Bots. `false`: Es gab
    /// nichts zu tun.
    pub fn save(&mut self, bots: &[(SavedBot, Changes)]) -> Result<bool> {
        let same = |(bot, changes): &(SavedBot, Changes)| {
            !changes.all && changes.parts.is_empty() && self.known.get(&bot.id) == Some(bot)
        };
        // Der haeufigste Fall kommt ohne die Platte aus.
        if bots.len() == self.known.len() && bots.iter().all(same) {
            return Ok(false);
        }
        // Sofort sperren: Wer erst liest und dann schreibt, scheitert sonst daran, dass
        // eine andere Verbindung dazwischen geschrieben hat.
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = write(&tx, &self.known, bots)?;
        if changed {
            tx.commit()?;
            self.known = bots
                .iter()
                .map(|(b, _)| (b.id.clone(), b.clone()))
                .collect();
        }
        Ok(changed)
    }

    /// Was ein Protokoll vor dem letzten Neustart enthielt.
    pub fn load_journal(&self, bot: &str, journal: &Journal) {
        if let Err(e) = journal.load(bot, &self.conn) {
            tracing::warn!("Ein Protokoll ist nicht lesbar: {e}");
        }
    }

    pub fn save_journals(&mut self, books: &[(String, Arc<Journal>)]) -> Result<()> {
        Ok(journal::save_all(&mut self.conn, books)?)
    }

    /// Schreibt oder loescht Messwerte, siehe `metrics.rs`.
    pub(crate) fn metrics<T>(
        &mut self,
        work: impl FnOnce(&mut Connection) -> rusqlite::Result<T>,
    ) -> Result<T> {
        Ok(work(&mut self.conn)?)
    }

    /// Legt einmal am Tag eine geprüfte Kopie an und entfernt die aeltesten.
    pub fn back_up(&self, now: u64) -> Result<()> {
        let days = (now as i64 + kit::berlin(now)) / 86_400;
        let (day, month, year) = kit::date(days);
        let name = format!("{}{year:04}-{month:02}-{day:02}.db", prefix(&self.file));
        let target = folder(&self.file).join(name);
        if target.exists() {
            return Ok(());
        }
        // Auch die Kopie vor dem Update enthaelt, was inzwischen geloescht wurde.
        let kept = kept(&self.file);
        let age = fs::metadata(&kept).and_then(|kept| kept.modified());
        if age.is_ok_and(|at| at.elapsed().is_ok_and(|age| age > KEPT)) {
            fs::remove_file(kept)?;
        }
        make_folder(&self.file)?;
        self.copy_to(&target)?;
        let all = backups(&self.file);
        for old in &all[..all.len().saturating_sub(BACKUPS)] {
            fs::remove_file(old)?;
        }
        Ok(())
    }

    /// Vollstaendige Kopie im laufenden Betrieb. Sie traegt ihren Namen erst, wenn sie
    /// geprüft auf der Platte liegt.
    pub fn copy_to(&self, target: &Path) -> Result<()> {
        copy(&self.conn, target)
    }
}

fn copy(conn: &Connection, target: &Path) -> Result<()> {
    let temp = beside(target, ".tmp");
    // Rest eines abgebrochenen Versuchs. VACUUM INTO will eine leere Datei.
    let _ = fs::remove_file(&temp);
    private(&temp)?;
    let name = temp
        .to_str()
        .ok_or_else(|| Error::Other(format!("{temp:?} enthält Zeichen, die SQLite nicht kennt")))?;
    conn.execute("VACUUM INTO ?1", [name])?;
    let copy = Connection::open_with_flags(&temp, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    check(&copy)?;
    drop(copy);
    OpenOptions::new().write(true).open(&temp)?.sync_all()?;
    fs::rename(&temp, target)?;
    Ok(())
}

/// Der Stand, bevor eine neue Fassung die Datenbank umgebaut hat.
fn kept(file: &Path) -> PathBuf {
    folder(file).join(format!("{}vor-update.db", prefix(file)))
}

fn keep(conn: &Connection, file: &Path) -> Result<PathBuf> {
    make_folder(file)?;
    let target = kept(file);
    copy(conn, &target)?;
    Ok(target)
}

fn make_folder(file: &Path) -> io::Result<()> {
    let folder = folder(file);
    if folder.exists() {
        return Ok(());
    }
    #[cfg(not(unix))]
    return fs::create_dir(&folder);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut fs::DirBuilder::new(), 0o700).create(&folder)
}

/// Kopie fuer eine Sicherung an einem anderen Ort, ueber eine eigene Verbindung.
pub fn snapshot(file: &Path, target: &Path) -> Result<()> {
    let _ = fs::remove_file(target);
    private(target)?;
    let name = target.to_str().ok_or_else(|| {
        Error::Other(format!(
            "{target:?} enthält Zeichen, die SQLite nicht kennt"
        ))
    })?;
    connect(file)?.execute("VACUUM INTO ?1", [name])?;
    Ok(())
}

/// Uebernimmt beim Beenden alles aus der Datei `-wal` in die Datenbank. Wer danach nur die
/// Datenbank kopiert, hat trotzdem alles.
pub fn settle(file: &Path) -> Result<()> {
    let conn = connect(file)?;
    let busy: bool = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))?;
    match busy {
        false => Ok(()),
        true => Err(Error::Other("Die Datenbank ist noch in Benutzung.".into())),
    }
}

/// Prueft eine zurueckgeholte Datenbank, ohne sie zu veraendern.
pub fn is_intact(file: &Path) -> Result<()> {
    check(&Connection::open_with_flags(
        file,
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?)
}

/// Zustand der Datenbank und ihrer Sicherungen.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Health {
    /// `None`: Die Pruefung wurde nicht fertig.
    pub intact: Option<bool>,
    /// Fassung des Aufbaus, siehe `VERSION`.
    pub format: i64,
    /// Bytes samt der Datei `-wal`.
    pub size: u64,
    /// Bytes, die SQLite darin gerade nicht braucht.
    pub spare: u64,
    /// Beschaedigte Datenbanken, die `open` beiseitegelegt hat.
    pub aside: usize,
    pub backups: usize,
    pub backup_size: u64,
}

/// Prueft die Datenbank im laufenden Betrieb, ohne etwas zu aendern. Dauert es laenger als
/// `patience`, bricht die Pruefung ab. `None`: Die Datei gibt es nicht.
pub fn health(file: &Path, patience: Duration) -> Option<Health> {
    let bytes = |file: &Path| fs::metadata(file).map_or(0, |found| found.len());
    if !file.is_file() {
        return None;
    }
    let backups = backups(file);
    let mut found = Health {
        size: bytes(file) + bytes(&beside(file, "-wal")),
        aside: aside(file),
        backups: backups.len(),
        backup_size: backups.iter().map(|backup| bytes(backup)).sum(),
        ..Health::default()
    };
    let Ok(conn) = Connection::open_with_flags(file, OpenFlags::SQLITE_OPEN_READ_ONLY) else {
        return Some(found);
    };
    let _ = conn.busy_timeout(Duration::from_secs(5));
    let ask = |name: &str| {
        conn.query_row(name, [], |r| r.get::<_, i64>(0))
            .unwrap_or(0)
    };
    found.format = ask("PRAGMA user_version");
    let spare = ask("PRAGMA freelist_count").saturating_mul(ask("PRAGMA page_size"));
    found.spare = u64::try_from(spare).unwrap_or(0);

    let (done, waiting) = mpsc::channel::<()>();
    let handle = conn.get_interrupt_handle();
    let watch = std::thread::Builder::new().name("pruefung".into());
    // Ist die Pruefung fertig, faellt `done` weg und der Faden endet sofort.
    let watch = watch.spawn(move || {
        if waiting.recv_timeout(patience) == Err(mpsc::RecvTimeoutError::Timeout) {
            handle.interrupt();
        }
    });
    if watch.is_err() {
        return Some(found);
    }
    let result = conn.query_row("PRAGMA quick_check(1)", [], |r| r.get::<_, String>(0));
    drop(done);
    found.intact = match result {
        Ok(text) => Some(text == "ok"),
        Err(e) => match e.sqlite_error_code() {
            Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase) => Some(false),
            _ => None,
        },
    };
    Some(found)
}

fn aside(file: &Path) -> usize {
    let start = beside(file, ".defekt-");
    let start = start.file_name().unwrap_or_default().to_string_lossy();
    let folder = match file.parent() {
        Some(folder) if !folder.as_os_str().is_empty() => folder,
        _ => Path::new("."),
    };
    let names = fs::read_dir(folder).into_iter().flatten().flatten();
    let names = names.map(|entry| entry.file_name().to_string_lossy().into_owned());
    names
        .filter(|name| name.starts_with(&*start))
        .filter(|name| !name.ends_with("-wal") && !name.ends_with("-shm"))
        .count()
}

/// Wann die letzte Sicherung entstand, in Sekunden seit 1970.
pub fn last_backup(file: &Path) -> Option<u64> {
    let newest = backups(file).pop()?;
    let made = fs::metadata(newest).ok()?.modified().ok()?;
    let made = made.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(made.as_secs())
}

/// Sperrdatei neben der Datenbank. Jeder Prozess mit Bots haelt sie, bis er alles
/// gespeichert hat. Das System gibt sie auch nach einem Absturz wieder frei.
fn latch(file: &Path) -> io::Result<fs::File> {
    let file = beside(file, ".lock");
    private(&file)?;
    fs::File::open(file)
}

pub fn hold(file: &Path) -> io::Result<fs::File> {
    let latch = latch(file)?;
    latch.lock_shared()?;
    Ok(latch)
}

/// Wartet nach einem Absturz des Hauptprozesses, bis die uebrigen Prozesse ihre Bots
/// getrennt und gespeichert haben. `false`: Sie sind immer noch da.
pub async fn wait_until_free(file: &Path) -> io::Result<bool> {
    if !beside(file, ".lock").exists() {
        return Ok(true);
    }
    let latch = latch(file)?;
    for _ in 0..240 {
        match latch.try_lock() {
            Ok(()) => return Ok(true),
            Err(fs::TryLockError::WouldBlock) => {
                tokio::time::sleep(Duration::from_millis(250)).await
            }
            Err(fs::TryLockError::Error(e)) => return Err(e),
        }
    }
    Ok(false)
}

/// Verbindung mit den Regeln, die fuer jede gelten.
pub fn connect(file: &Path) -> Result<Connection> {
    let conn = Connection::open(file)?;
    conn.busy_timeout(Duration::from_secs(5))?;
    // FULL: Erst wenn die Platte den Empfang bestaetigt hat, gilt etwas als gespeichert.
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = FULL;
         PRAGMA fullfsync = ON;
         PRAGMA checkpoint_fullfsync = ON;
         PRAGMA foreign_keys = ON;
         PRAGMA trusted_schema = OFF;
         PRAGMA secure_delete = ON;",
    )?;
    Ok(conn)
}

fn check(conn: &Connection) -> Result<()> {
    let result: String = conn.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
    match result.as_str() {
        "ok" => Ok(()),
        _ => Err(Error::Broken(result)),
    }
}

/// Legt die Tabellen an und uebernimmt eine vorhandene JSON-Datei, alles oder nichts.
/// Die alte Datei bleibt unveraendert liegen.
fn create(conn: &mut Connection, file: &Path) -> Result<()> {
    let old = legacy(file, "json");
    let state = match &old {
        Some(json) => match serde_json::from_slice::<Legacy>(&fs::read(json)?) {
            Ok(state) => state,
            Err(_) => {
                let aside = beside(json, &format!(".defekt-{}", uuid::Uuid::new_v4()));
                fs::rename(json, &aside)?;
                tracing::warn!("Der gespeicherte Stand ist unlesbar und liegt jetzt in {aside:?}");
                Legacy::default()
            }
        },
        None => Legacy::default(),
    };
    let mut bots = vec![];
    for old in state.bots {
        bots.push((old.bot, Store::load(old.store).changes()?));
    }
    let tx = conn.transaction()?;
    tx.execute_batch(SCHEMA)?;
    tx.execute_batch(auth::SCHEMA)?;
    tx.execute_batch(auth::second::SCHEMA)?;
    tx.execute_batch(uptime::SCHEMA)?;
    tx.execute_batch(auth::SCHEMA_6)?;
    tx.execute_batch(uptime::SCHEMA_6)?;
    tx.execute_batch(auth::SCHEMA_7)?;
    tx.execute_batch(auth::SCHEMA_8)?;
    tx.execute_batch(auth::SCHEMA_9)?;
    tx.execute_batch(feeds::SCHEMA)?;
    tx.execute_batch(journal::SCHEMA)?;
    tx.execute_batch(extras::SCHEMA)?;
    tx.execute_batch(queues::SCHEMA)?;
    tx.execute_batch(metrics::SCHEMA)?;
    tx.execute_batch(configs::SCHEMA)?;
    write(&tx, &Known::new(), &bots)?;
    tx.pragma_update(None, "user_version", VERSION)?;
    tx.commit()?;
    if let (Some(json), false) = (old, bots.is_empty()) {
        tracing::info!("{} Bots aus {json:?} übernommen", bots.len());
    }
    Ok(())
}

type Parts = BTreeMap<(String, u64), Value>;
/// Feld und Schluessel, beim Rest eines Moduls beide leer.
type Rows = BTreeMap<(String, String), String>;

fn saved(conn: &Connection) -> Result<Vec<SavedBot>> {
    let mut query = conn.prepare_cached(
        "SELECT id, name, modules, rules, token, ai_key, presence, user_id, running
         FROM bots ORDER BY position",
    )?;
    let mut rows = query.query([])?;
    let mut all = vec![];
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        all.push(SavedBot {
            history: configs::load(conn, &id)?,
            id,
            name: row.get(1)?,
            modules: serde_json::from_str(&row.get::<_, String>(2)?)?,
            rules: row.get(3)?,
            token: row.get(4)?,
            ai_key: row.get(5)?,
            presence: serde_json::from_str(&row.get::<_, String>(6)?)?,
            user_id: row.get::<_, Option<i64>>(7)?.map(|id| id as u64),
            running: row.get(8)?,
        });
    }
    Ok(all)
}

/// Neue Bots kommen ans Ende, die Reihenfolge der anderen bleibt.
fn write(tx: &Transaction, known: &Known, bots: &[(SavedBot, Changes)]) -> Result<bool> {
    let mut changed = false;
    let all: HashSet<_> = bots.iter().map(|(bot, _)| &bot.id).collect();
    for gone in known.keys().filter(|id| !all.contains(id)) {
        changed = true;
        tx.execute("DELETE FROM bots WHERE id = ?1", [gone])?;
        tx.execute("DELETE FROM journal WHERE bot = ?1", [gone])?;
    }
    for (bot, _) in bots {
        if known.get(&bot.id) != Some(bot) {
            changed = true;
            tx.execute(
                "INSERT INTO bots VALUES (?1, (SELECT coalesce(max(position), -1) + 1 FROM bots),
                 ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT (id) DO UPDATE SET name = ?2, modules = ?3, rules = ?4, token = ?5,
                 ai_key = ?6, presence = ?7, user_id = ?8, running = ?9",
                params![
                    bot.id,
                    bot.name,
                    serde_json::to_string(&bot.modules)?,
                    bot.rules,
                    bot.token,
                    bot.ai_key,
                    serde_json::to_string(&bot.presence)?,
                    bot.user_id.map(|id| id as i64),
                    bot.running,
                ],
            )?;
            let old = known.get(&bot.id).map_or(&[][..], |old| &old.history);
            configs::write(tx, &bot.id, old, &bot.history)?;
        }
    }
    for (bot, changes) in bots {
        if changes.all {
            changed |= forget_missing(tx, &bot.id, &changes.parts)?;
        }
        for part in &changes.parts {
            changed |= write_part(tx, &bot.id, part)?;
        }
    }
    Ok(changed)
}

/// Loescht Module und Server, die es bei diesem Bot nicht mehr gibt.
fn forget_missing(tx: &Transaction, bot: &str, parts: &[Part]) -> Result<bool> {
    let mut query = tx.prepare_cached("SELECT DISTINCT module, guild FROM data WHERE bot = ?1")?;
    let rows = query.query_map([bot], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
    let mut changed = false;
    for row in rows.collect::<rusqlite::Result<Vec<_>>>()? {
        let known = |p: &Part| p.module == row.0 && p.guild as i64 == row.1;
        if !parts.iter().any(known) {
            changed = true;
            tx.execute(
                "DELETE FROM data WHERE bot = ?1 AND module = ?2 AND guild = ?3",
                params![bot, row.0, row.1],
            )?;
        }
    }
    Ok(changed)
}

fn write_part(tx: &Transaction, bot: &str, part: &Part) -> Result<bool> {
    let guild = part.guild as i64;
    let mut new = split(part)?;
    let mut gone = vec![];
    {
        let mut query = tx.prepare_cached(
            "SELECT field, key, value FROM data WHERE bot = ?1 AND module = ?2 AND guild = ?3",
        )?;
        let mut rows = query.query(params![bot, part.module, guild])?;
        while let Some(row) = rows.next()? {
            let id = (row.get(0)?, row.get(1)?);
            match new.get(&id) {
                Some(value) if row.get_ref(2)?.as_str() == Ok(value.as_str()) => {
                    new.remove(&id);
                }
                Some(_) => {}
                None => gone.push(id),
            }
        }
    }
    for (field, key) in &gone {
        tx.prepare_cached(
            "DELETE FROM data WHERE bot = ?1 AND module = ?2 AND guild = ?3
             AND field = ?4 AND key = ?5",
        )?
        .execute(params![bot, part.module, guild, field, key])?;
    }
    for ((field, key), value) in &new {
        tx.prepare_cached(
            "INSERT INTO data VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT DO UPDATE SET value = ?6",
        )?
        .execute(params![bot, part.module, guild, field, key, value])?;
    }
    Ok(!gone.is_empty() || !new.is_empty())
}

fn split(part: &Part) -> Result<Rows> {
    let fields = SPLIT.iter().find(|(module, _)| *module == part.module);
    let fields = fields.map_or(&[][..], |(_, fields)| fields);
    let mut rows = Rows::new();
    let rest = match &part.value {
        Value::Object(all) if !fields.is_empty() => {
            let mut rest = Map::new();
            for (name, value) in all {
                match value {
                    Value::Object(entries) if fields.contains(&name.as_str()) => {
                        for (key, value) in entries {
                            let id = (name.clone(), key.clone());
                            rows.insert(id, serde_json::to_string(value)?);
                        }
                    }
                    _ => {
                        rest.insert(name.clone(), value.clone());
                    }
                }
            }
            serde_json::to_string(&rest)?
        }
        value => serde_json::to_string(value)?,
    };
    rows.insert(Default::default(), rest);
    Ok(rows)
}

fn move_away(file: &Path, suffix: &str) -> io::Result<()> {
    fs::rename(file, beside(file, suffix))?;
    for end in ["-wal", "-shm"] {
        let from = beside(file, end);
        if from.exists() {
            fs::rename(from, beside(&beside(file, suffix), end))?;
        }
    }
    Ok(())
}

fn folder(file: &Path) -> PathBuf {
    file.with_file_name("backups")
}

fn prefix(file: &Path) -> String {
    let stem = file.file_stem().unwrap_or_default();
    format!("{}-", stem.to_string_lossy())
}

/// Vorhandene Sicherungen, die aelteste zuerst. Andere Dateien im Ordner zaehlen nicht.
fn backups(file: &Path) -> Vec<PathBuf> {
    let prefix = prefix(file);
    let is_date = |text: &str| {
        text.len() == 10
            && text.bytes().enumerate().all(|(i, b)| match i {
                4 | 7 => b == b'-',
                _ => b.is_ascii_digit(),
            })
    };
    let mut all: Vec<_> = fs::read_dir(folder(file))
        .into_iter()
        .flatten()
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let date = name.strip_prefix(&prefix);
            date.and_then(|d| d.strip_suffix(".db"))
                .is_some_and(is_date)
        })
        .collect();
    all.sort();
    all
}

/// Legt die Datei nur fuer das eigene Konto lesbar an. SQLite uebernimmt die Rechte
/// fuer seine Begleitdateien.
fn private(file: &Path) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.append(true).create(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(file).map(drop)
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use serde_json::json;

    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Self {
            let name = format!("discord-bmi-{}", uuid::Uuid::new_v4());
            let dir = std::env::temp_dir().join(name);
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }

        fn db(&self) -> PathBuf {
            self.0.join("discord-bmi.db")
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_file_alone_is_complete_after_the_end() {
        let folder = Folder::new();
        // Beim Beenden sind die anderen Verbindungen noch offen.
        let open = connect(&folder.db()).unwrap();
        open.execute_batch("CREATE TABLE t (x); INSERT INTO t VALUES ('Probe');")
            .unwrap();
        let copy = folder.0.join("kopie.db");
        let read = || -> rusqlite::Result<String> {
            fs::copy(folder.db(), &copy).unwrap();
            Connection::open(&copy)?.query_row("SELECT x FROM t", [], |r| r.get(0))
        };
        assert!(read().is_err());
        settle(&folder.db()).unwrap();
        assert_eq!(read().unwrap(), "Probe");
    }

    #[test]
    fn health_tells_a_broken_database_from_a_good_one() {
        let folder = Folder::new();
        let file = folder.db();
        let wait = Duration::from_secs(20);
        assert_eq!(health(&file, wait), None);
        // Nachsehen legt nichts an.
        assert!(!file.exists());

        let (db, _) = Db::open(&file).unwrap();
        db.back_up(1_800_000_000).unwrap();
        let found = health(&file, wait).unwrap();
        assert_eq!((found.intact, found.format), (Some(true), VERSION));
        assert_eq!((found.backups, found.aside), (1, 0));
        assert!(found.size > 0 && found.backup_size > 0);
        drop(db);

        for end in ["", "-wal"] {
            fs::write(folder.0.join(format!("discord-bmi.db.defekt-x{end}")), "x").unwrap();
        }
        assert_eq!(health(&file, wait).unwrap().aside, 1);

        fs::write(&file, "das ist keine Datenbank, sondern nur ein Satz").unwrap();
        for end in ["-wal", "-shm"] {
            let _ = fs::remove_file(beside(&file, end));
        }
        assert_eq!(health(&file, wait).unwrap().intact, Some(false));
    }

    /// Jedes Modul mit Daten, so wie sie bis 0.2 in der JSON-Datei standen.
    fn old_state() -> Value {
        json!({"bots": [{
            "id": "a", "name": "Nova", "modules": ["ping", "levels"], "rules": "Nett sein",
            "token": "00ff", "ai_key": null, "user_id": 1200000000000000002u64, "running": true,
            "store": {
                "giveaways": [["11", {"guild": "5", "channel": "6", "prize": "Schlüssel", "winners": 1,
                    "ends_at": 99, "entrants": ["7"], "drawn": null, "announced": false, "attempts": 0}]],
                "roles": [["5", "12", "👍", "8", "👍"]],
                "music": [["5", {"settings": {"dj": "8", "intros": {"7": "hupe"}}}]],
                "welcome": [["5", {"channel": "6", "text": "Hallo \"{user}\""}]],
                "logs": [["5", {}]],
                "protection": [["5", {}]],
                "cases": [["5", {"warnings": {"7": [{"by": "8", "at": 1, "reason": "Spam"}]}}]],
                "tickets": [["5", {"count": 3, "open": {"9": {"user": "7", "number": 3, "at": 4, "claimed": null}}}]],
                "custom": [["5", {"commands": {"regeln": "Lies #regeln"}}]],
                "panels": [["5", {}]],
                "backups": [["5", []]],
                "levels": [["5", {"users": {"7": {"xp": 10}, "8": {"xp": 20}}, "rewards": {"10": "8"}}],
                    ["1200000000000000001", {"users": {"7": {"xp": 1}}}]],
                "community": [["5", {"birthdays": {"7": [24, 12]}, "away": {"8": ["Urlaub", 5]}}]],
                "stats": [["5", {"days": {"20814": {"messages": 3}}, "invited": {"7": [2, 1]}, "by": {"8": "7"}}]],
                "events": [["5", {}]],
                "rooms": [["5", {}]],
                "economy": [["5", {"users": {"7": {"coins": 50, "items": {"Hut": 1}}}, "unit": "Taler"}]],
                "games": [["5", {"quiz": {"7": 4}, "record": 12}]],
                "cards": [["5", {"albums": {"7": {"cards": {"3": 2}, "used": 1}}}]],
                "feeds": [["5", {}]],
                "ai": [["5", {}]]
            }
        }, {"id": "b", "name": "Zwei", "modules": [], "rules": "", "token": null}]})
    }

    type Values = Vec<(&'static str, u64, Value)>;

    fn values(loaded: Loaded) -> Vec<(SavedBot, Values)> {
        let parts = |store| {
            let changes = Store::load(store).changes().unwrap();
            let mut parts: Vec<_> = changes
                .parts
                .into_iter()
                .map(|p| (p.module, p.guild, p.value))
                .collect();
            parts.sort_by_key(|p| (p.0, p.1));
            parts
        };
        loaded.into_iter().map(|(b, s)| (b, parts(s))).collect()
    }

    fn count(db: &Db) -> i64 {
        let count = db
            .conn
            .query_row("SELECT count(*) FROM data", [], |r| r.get(0));
        count.unwrap()
    }

    fn bot(id: &str) -> SavedBot {
        serde_json::from_value(
            json!({"id": id, "name": id, "modules": [], "rules": "", "token": null}),
        )
        .unwrap()
    }

    fn level(guild: u64, users: Value) -> Part {
        Part {
            module: "levels",
            guild,
            value: json!({"users": users, "text": ""}),
        }
    }

    #[test]
    fn json_file_is_taken_over_completely_and_stays() {
        let dir = Folder::new();
        let old = dir.0.join("botdeck.json");
        let text = old_state().to_string();
        fs::write(&old, &text).unwrap();
        let expected = serde_json::from_str::<Legacy>(&text).unwrap();
        let expected = values(
            expected
                .bots
                .into_iter()
                .map(|b| (b.bot, b.store))
                .collect(),
        );
        // Jedes Modul ist dabei, `levels` auf zwei Servern.
        assert_eq!(expected[0].1.len(), 22);

        let (db, first) = Db::open(&dir.db()).unwrap();
        assert_eq!(values(first), expected);
        drop(db);
        assert_eq!(fs::read_to_string(&old).unwrap(), text);

        // Ab jetzt zaehlt nur noch die Datenbank.
        fs::write(&old, "{kaputt").unwrap();
        let (mut db, again) = Db::open(&dir.db()).unwrap();
        assert_eq!(values(again), expected);
        let (_, again) = Db::open(&dir.db()).unwrap();
        let same: Vec<_> = again
            .into_iter()
            .map(|(b, s)| (b, Store::load(s).changes().unwrap()))
            .collect();
        assert!(!db.save(&same).unwrap(), "unverändert, aber geschrieben");
    }

    #[test]
    fn only_differences_are_written_and_removed_things_disappear() {
        let dir = Folder::new();
        let (mut db, _) = Db::open(&dir.db()).unwrap();
        let save = |db: &mut Db, all, parts| db.save(&[(bot("a"), Changes { all, parts })]);
        let users = json!({"1": {"xp": 1}, "2": {"xp": 2}});
        assert!(save(
            &mut db,
            true,
            vec![level(5, users.clone()), level(6, users)]
        )
        .unwrap());
        assert_eq!(count(&db), 6);

        let writes = |db: &Db| db.conn.total_changes();
        let before = writes(&db);
        let users = json!({"1": {"xp": 9}, "2": {"xp": 2}});
        assert!(save(&mut db, false, vec![level(5, users.clone())]).unwrap());
        assert_eq!(writes(&db) - before, 1);
        assert!(!save(&mut db, false, vec![level(5, users)]).unwrap());

        // Ein Mitglied weniger, dann ein Server weniger, dann der ganze Bot.
        assert!(save(&mut db, false, vec![level(5, json!({"1": {"xp": 9}}))]).unwrap());
        assert_eq!(count(&db), 5);
        assert!(save(&mut db, true, vec![level(5, json!({"1": {"xp": 9}}))]).unwrap());
        assert_eq!(count(&db), 2);
        assert!(db.save(&[]).unwrap());
        assert_eq!(count(&db), 0);
    }

    #[test]
    fn games_with_own_data_survive_and_grow_row_by_row() {
        let dir = Folder::new();
        let (mut db, _) = Db::open(&dir.db()).unwrap();
        let of = |module, field: &str, own: Value| Part {
            module,
            guild: 5,
            value: json!({field: {"7": own.clone(), "8": own}, "settings": {"channel": "3"}}),
        };
        let parts = vec![
            of("adventure", "heroes", json!({"class": "mage", "xp": 60})),
            of("pets", "pets", json!({"kind": "fox", "name": "Rot"})),
            of(
                "fishing",
                "anglers",
                json!({"caught": {"3": {"count": 2, "best": 20}}, "basket": {"3": 2}}),
            ),
        ];
        let parts = Changes { all: true, parts };
        assert!(db.save(&[(bot("a"), parts)]).unwrap());
        // Je Modul die Einstellungen und zwei Mitglieder.
        assert_eq!(count(&db), 9);
        drop(db);
        let (_, loaded) = Db::open(&dir.db()).unwrap();
        let find = |all: &Values, module: &str| {
            let found = all.iter().find(|p| p.0 == module);
            found.unwrap().2.clone()
        };
        let saved = &values(loaded)[0].1;
        let hero = &find(saved, "adventure")["heroes"]["7"];
        assert_eq!((&hero["class"], &hero["xp"]), (&json!("mage"), &json!(60)));
        assert_eq!(find(saved, "pets")["pets"]["8"]["name"], "Rot");
        let fishing = find(saved, "fishing");
        assert_eq!(fishing["anglers"]["7"]["caught"]["3"]["best"], 20);
        assert_eq!(fishing["settings"]["channel"], "3");
    }

    #[test]
    fn failed_changes_are_offered_again() {
        let store = Store::load(StoreData::default());
        assert!(store.changes().unwrap().all);
        assert!(!store.changes().unwrap().all);
        store.save_again();
        assert!(store.changes().unwrap().all);
    }

    #[test]
    fn a_broken_database_is_replaced_by_the_newest_good_backup() {
        let dir = Folder::new();
        let file = dir.db();
        let (mut db, _) = Db::open(&file).unwrap();
        let day = 86_400;
        for n in 1..=20u64 {
            let changes = Changes {
                all: true,
                parts: vec![],
            };
            db.save(&[(bot(&format!("tag{n}")), changes)]).unwrap();
            db.back_up(n * day).unwrap();
            // Am selben Tag entsteht keine zweite.
            db.back_up(n * day + 60).unwrap();
        }
        drop(db);
        let all = backups(&file);
        assert_eq!(all.len(), BACKUPS);
        assert!(all[0].ends_with("discord-bmi-1970-01-08.db"), "{all:?}");
        assert!(all[13].ends_with("discord-bmi-1970-01-21.db"), "{all:?}");

        fs::write(&all[13], "auch kaputt").unwrap();
        fs::write(folder(&file).join("discord-bmi-notizen.db"), "fremd").unwrap();
        // Mitten in der Datei zerstoert, der Kopf stimmt noch.
        let mut bytes = fs::read(&file).unwrap();
        bytes[4096..].fill(0xaa);
        fs::write(&file, &bytes).unwrap();
        let (db, loaded) = Db::open(&file).unwrap();
        assert_eq!(loaded[0].0.id, "tag19");
        drop(db);
        let aside = |entry: fs::DirEntry| {
            let name = entry.file_name().into_string().unwrap();
            name.contains(".defekt-")
        };
        let mut files = fs::read_dir(&dir.0).unwrap();
        assert!(files.any(|f| aside(f.unwrap())));
    }

    #[test]
    fn a_failed_backup_never_advances_the_database_version() {
        let dir = Folder::new();
        let file = dir.db();
        let (db, _) = Db::open(&file).unwrap();
        db.conn.pragma_update(None, "user_version", 11).unwrap();
        drop(db);
        // Ein Verzeichnis am Ziel verhindert das Umbenennen auch als Administrator.
        fs::create_dir_all(kept(&file)).unwrap();
        assert!(matches!(Db::open(&file), Err(Error::Other(e)) if e.contains("Sicherung")));
        let version = |path: &Path| {
            Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
                .unwrap()
                .query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))
                .unwrap()
        };
        assert_eq!(version(&file), 11);
        fs::remove_dir(kept(&file)).unwrap();
        drop(Db::open(&file).unwrap());
        assert_eq!(version(&kept(&file)), 11);
        assert_eq!(version(&file), VERSION);
    }

    #[test]
    fn a_version_ten_database_keeps_its_bots_and_gets_both_histories() {
        let dir = Folder::new();
        let (mut db, _) = Db::open(&dir.db()).unwrap();
        db.save(&[(
            bot("nova"),
            Changes {
                all: true,
                parts: vec![],
            },
        )])
        .unwrap();
        db.conn
            .execute_batch(
                "DROP TABLE configs;
             DROP TABLE metric_load;
             DROP TABLE metric_pings;
             DROP TABLE metric_commands;
             PRAGMA user_version = 10;",
            )
            .unwrap();
        drop(db);
        for _ in 0..2 {
            let (db, loaded) = Db::open(&dir.db()).unwrap();
            assert_eq!(loaded[0].0.id, "nova");
            let tables: i64 = db
                .conn
                .query_row(
                    "SELECT count(*) FROM sqlite_schema WHERE type = 'table'
                 AND name IN ('configs', 'metric_load', 'metric_pings', 'metric_commands')",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(tables, 4);
        }
    }

    #[test]
    fn a_database_without_accounts_gets_them() {
        let dir = Folder::new();
        let (mut db, _) = Db::open(&dir.db()).unwrap();
        let changes = Changes {
            all: true,
            parts: vec![level(5, json!({"1": {"xp": 1}}))],
        };
        db.save(&[(bot("a"), changes)]).unwrap();
        // Stellt den Aufbau einer frueheren Fassung her, nur die Bots bleiben.
        let back = |db: Db, version: i64, tables: &[&str]| {
            let query = "SELECT name FROM sqlite_schema WHERE type = 'table'
                         AND name NOT IN ('bots', 'data', 'sqlite_sequence')";
            let mut names = db.conn.prepare(query).unwrap();
            let names = names.query_map([], |r| r.get(0)).unwrap();
            let names: Vec<String> = names.collect::<rusqlite::Result<_>>().unwrap();
            db.conn.execute_batch("PRAGMA foreign_keys = OFF").unwrap();
            for name in names {
                db.conn
                    .execute_batch(&format!("DROP TABLE {name}"))
                    .unwrap();
            }
            for table in tables {
                db.conn.execute_batch(table).unwrap();
            }
            db.conn
                .pragma_update(None, "user_version", version)
                .unwrap();
        };
        // Bis 0.3 gab es keine Anmeldung.
        back(db, 1, &[]);
        let (db, loaded) = Db::open(&dir.db()).unwrap();
        assert_eq!(loaded[0].0.id, "a");
        assert_eq!(count(&db), 2);
        assert!(auth::reset(&dir.db(), None).is_err(), "noch kein Konto");

        // 0.4.0 hatte ein Passwort für alle.
        let login = "
            CREATE TABLE login (one INTEGER PRIMARY KEY CHECK (one = 1), hash TEXT NOT NULL) STRICT;
            CREATE TABLE sessions (id TEXT PRIMARY KEY, created INTEGER NOT NULL) STRICT;
            INSERT INTO login VALUES (1, '$argon2id$alt');
            INSERT INTO sessions VALUES ('x', 5);";
        back(db, 2, &[login]);
        let (db, loaded) = Db::open(&dir.db()).unwrap();
        assert_eq!((loaded.len(), count(&db)), (1, 2));
        let account = |db: &Db| {
            let query = "SELECT name, admin, hash, (SELECT count(*) FROM sessions) FROM accounts";
            let row = |r: &rusqlite::Row| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?));
            db.conn.query_row(query, [], row).unwrap()
        };
        let hash = Some("$argon2id$alt".to_owned());
        assert_eq!(account(&db), ("admin".to_owned(), true, hash.clone(), 0));

        // 0.5.0 maß die Verfügbarkeit noch nicht, 0.6.0 kannte keinen zweiten Faktor und die
        // Fassung danach keine Gruppen. Konten und Messwerte bleiben, Geräte melden sich neu an.
        let own = "INSERT INTO accounts VALUES ('1', 'admin', 'admin', '$argon2id$alt', 1, 0, 5);
                   INSERT INTO sessions VALUES ('x', '1', 5);
                   INSERT INTO history VALUES (5, 'admin', '', 'x');";
        let measured = "INSERT INTO uptime VALUES ('a', 1, 2, 3);
                        INSERT INTO outages (bot, started) VALUES ('a', 5);";
        let (login, second, uptime) = (auth::SCHEMA, auth::second::SCHEMA, uptime::SCHEMA);
        back(db, 3, &[login, own]);
        let (db, _) = Db::open(&dir.db()).unwrap();
        assert_eq!(account(&db), ("admin".to_owned(), true, hash.clone(), 0));
        back(db, 4, &[login, own, uptime, measured]);
        let (db, _) = Db::open(&dir.db()).unwrap();
        assert_eq!(account(&db), ("admin".to_owned(), true, hash.clone(), 0));
        let on = "UPDATE policy SET second = 1";
        back(db, 5, &[login, own, uptime, measured, second, on]);
        let (db, _) = Db::open(&dir.db()).unwrap();
        assert_eq!(account(&db), ("admin".to_owned(), true, hash, 0));
        let query = "SELECT up + (SELECT second FROM policy) + (SELECT mailed FROM outages)
                     FROM uptime";
        let sum: i64 = db.conn.query_row(query, [], |r| r.get(0)).unwrap();
        assert_eq!(sum, 5, "ein alter Ausfall ergibt keinen Brief");

        // 0.11.0 zeigte Besuchern nur den Zustand. Was schon öffentlich war, bleibt es, und
        // mehr kommt nicht von selbst dazu.
        let ten = "ALTER TABLE status DROP COLUMN extras; ALTER TABLE status DROP COLUMN about;
                   DROP TABLE queues;";
        let old = format!(
            "{ten} INSERT INTO status (bot, shown) VALUES ('a', 1); PRAGMA user_version = 9"
        );
        db.conn.execute_batch(&old).unwrap();
        drop(db);
        let (db, _) = Db::open(&dir.db()).unwrap();
        // Der Weg zurück: Die Kopie ist noch die alte Fassung, mit allen Daten.
        let copy = Connection::open(kept(&dir.db())).unwrap();
        let old = "SELECT count(*) + (SELECT user_version FROM pragma_user_version) FROM status";
        assert_eq!(copy.query_row(old, [], |r| r.get::<_, i64>(0)).unwrap(), 10);
        assert!(copy.prepare("SELECT extras FROM status").is_err());
        drop(copy);
        assert!(!backups(&dir.db()).contains(&kept(&dir.db())));
        let query = "SELECT shown || extras || about FROM status WHERE bot = 'a'";
        let row: String = db.conn.query_row(query, [], |r| r.get(0)).unwrap();
        assert_eq!(row, "1[]");
        db.conn.execute_batch("SELECT * FROM queues").unwrap();

        // Nimmt zurück, was Fassung 9 und 10 an vorhandenen Tabellen geändert haben.
        let nine = "ALTER TABLE status DROP COLUMN extras; ALTER TABLE status DROP COLUMN about;
                    DROP TABLE queues;
                    ALTER TABLE policy DROP COLUMN length; ALTER TABLE policy DROP COLUMN load;
                    ALTER TABLE accounts DROP COLUMN short;
                    ALTER TABLE sessions DROP COLUMN address;
                    ALTER TABLE sessions DROP COLUMN latest;
                    DROP TABLE tastes; DROP TABLE posts; DROP TABLE feeds; DROP TABLE journal;";
        // 0.7.0 kannte keine Gäste. Dabei bleiben auch die Geräte angemeldet.
        db.conn
            .execute_batch(&format!(
                "{nine} INSERT INTO sessions (id, account, created) VALUES ('y', '1', 5);
                 DROP TABLE guests; DROP TABLE open_bots; DROP TABLE discord;
                 DROP TABLE settings; DROP TABLE former; PRAGMA user_version = 6",
            ))
            .unwrap();
        drop(db);
        let (db, loaded) = Db::open(&dir.db()).unwrap();
        assert_eq!((loaded.len(), account(&db).3), (1, 1));
        let query = "SELECT (SELECT count(*) FROM guests) + (SELECT count(*) FROM open_bots)";
        let sum: i64 = db.conn.query_row(query, [], |r| r.get(0)).unwrap();
        assert_eq!(sum, 0);

        // 0.8.0 kannte weder Rechtstexte noch einen zweiten Ort für Sicherungen.
        let old = format!("{nine} DROP TABLE settings; DROP TABLE former; PRAGMA user_version = 7");
        db.conn.execute_batch(&old).unwrap();
        drop(db);
        let (db, _) = Db::open(&dir.db()).unwrap();
        assert_eq!(account(&db).3, 1);
        db.conn.execute_batch("SELECT * FROM settings").unwrap();

        // 0.10.0 vergaß Protokolle beim Neustart und kannte keine eigenen Einstellungen.
        let old = format!("{nine} PRAGMA user_version = 8");
        db.conn.execute_batch(&old).unwrap();
        drop(db);
        let (db, loaded) = Db::open(&dir.db()).unwrap();
        assert_eq!((loaded.len(), account(&db).3), (1, 1));
        let query = "SELECT length * 10 + load FROM policy";
        let rules: i64 = db.conn.query_row(query, [], |r| r.get(0)).unwrap();
        assert_eq!(rules, 120);

        assert!(auth::reset(&dir.db(), Some("anna")).is_err());
        let (name, token) = auth::reset(&dir.db(), None).unwrap();
        assert_eq!((name.as_str(), token.len()), ("admin", 64));
        assert_eq!(account(&db), ("admin".to_owned(), true, None, 0));
        assert!(auth::reset(&dir.0.join("fehlt.db"), None).is_err());
    }

    #[test]
    fn journals_survive_a_restart() {
        let dir = Folder::new();
        let (mut db, _) = Db::open(&dir.db()).unwrap();
        let all = Changes {
            all: true,
            parts: vec![],
        };
        db.save(&[(bot("a"), all)]).unwrap();
        let rows = |db: &Db| -> i64 {
            let query = "SELECT count(*) FROM journal";
            db.conn.query_row(query, [], |r| r.get(0)).unwrap()
        };
        let book: Arc<Journal> = Arc::default();
        let books = [
            ("a".to_owned(), book.clone()),
            ("weg".to_owned(), Arc::default()),
        ];
        books[1].1.add(journal::Level::Info, "", None, "vergessen");
        for text in ["eins", "zwei", "zwei"] {
            book.add(journal::Level::Warn, "music", None, text);
        }
        db.save_journals(&books).unwrap();
        assert!(!book.has_changes());
        assert_eq!(rows(&db), 3);
        // Nach einem Fehler steht wieder alles an, doppelt wird nichts.
        book.add(journal::Level::Info, "", None, "drei");
        db.conn.execute_batch("PRAGMA query_only = 1").unwrap();
        assert!(db.save_journals(&books).is_err());
        db.conn.execute_batch("PRAGMA query_only = 0").unwrap();
        db.save_journals(&books).unwrap();
        assert_eq!(rows(&db), 4);
        drop(db);

        let (mut db, _) = Db::open(&dir.db()).unwrap();
        assert_eq!(rows(&db), 3, "den anderen Bot gibt es nicht");
        let later: Arc<Journal> = Arc::default();
        later.add(journal::Level::Info, "", None, "vier");
        db.load_journal("a", &later);
        let texts: Vec<_> = later.entries().into_iter().map(|e| e.text).collect();
        assert_eq!(texts, ["vier", "drei", "zwei", "eins"]);
        let two = &later.entries()[2];
        assert_eq!((two.times, two.area), (2, "music"));
        later.clear();
        let books = [("a".to_owned(), later)];
        db.save_journals(&books).unwrap();
        assert_eq!(rows(&db), 0);
    }

    #[test]
    fn a_newer_database_is_left_alone() {
        let dir = Folder::new();
        let (db, _) = Db::open(&dir.db()).unwrap();
        db.conn.pragma_update(None, "user_version", 99).unwrap();
        drop(db);
        let result = Db::open(&dir.db()).map(|_| ());
        assert!(matches!(result, Err(Error::Other(e)) if e.contains("neuere Version")));
        assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn other_accounts_cannot_read_anything() {
        use std::os::unix::fs::PermissionsExt;
        let dir = Folder::new();
        let (mut db, _) = Db::open(&dir.db()).unwrap();
        let changes = Changes {
            all: true,
            parts: vec![],
        };
        db.save(&[(bot("a"), changes)]).unwrap();
        db.back_up(0).unwrap();
        let mode = |f: &Path| fs::metadata(f).unwrap().permissions().mode() & 0o777;
        for end in ["", "-wal", "-shm"] {
            assert_eq!(mode(&beside(&dir.db(), end)), 0o600, "{end}");
        }
        assert_eq!(mode(&folder(&dir.db())), 0o700);
        assert_eq!(mode(&backups(&dir.db())[0]), 0o600);
    }

    /// Schreibt, bis der Test darunter diesen Prozess hart beendet.
    #[test]
    #[ignore = "wird von a_killed_process_loses_nothing_confirmed gestartet"]
    fn crash_writer() {
        let Some(file) = std::env::var_os("CRASH_DB") else {
            return;
        };
        let (mut db, _) = Db::open(Path::new(&file)).unwrap();
        for n in 1..u64::MAX {
            // Alle Mitglieder tragen dieselbe Zahl, halbe Schritte fielen also auf.
            let users: Map<_, _> = (1..=200)
                .map(|user: u64| (user.to_string(), json!({"xp": n})))
                .collect();
            let changes = Changes {
                all: true,
                parts: vec![level(5, users.into())],
            };
            db.save(&[(bot("a"), changes)]).unwrap();
            eprintln!("gespeichert {n}");
        }
    }

    #[test]
    fn a_killed_process_loses_nothing_confirmed() {
        use std::io::{BufRead, BufReader};
        let dir = Folder::new();
        for round in 0..5u64 {
            let mut child = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--ignored", "--exact", "--nocapture"])
                .arg("state::tests::crash_writer")
                .env("CRASH_DB", dir.db())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .unwrap();
            let mut lines = BufReader::new(child.stderr.take().unwrap()).lines();
            let number = |line: String| line.strip_prefix("gespeichert ")?.parse::<u64>().ok();
            let mut last = 0;
            let started = Instant::now();
            while last < 5 || started.elapsed() < Duration::from_millis(40 + round * 13) {
                last = number(lines.next().unwrap().unwrap()).unwrap_or(last);
            }
            child.kill().unwrap();
            child.wait().unwrap();
            last = lines
                .map_while(io::Result::ok)
                .filter_map(number)
                .last()
                .unwrap_or(last);

            let (_, loaded) = Db::open(&dir.db()).unwrap();
            let (_, parts) = values(loaded).remove(0);
            let levels = parts.iter().find(|p| p.0 == "levels").unwrap();
            let users = levels.2["users"].as_object().unwrap();
            let xp = users["1"]["xp"].as_u64().unwrap();
            assert_eq!(users.len(), 200);
            assert!(users.values().all(|u| u["xp"] == xp), "halb gespeichert");
            // Hoechstens der eine Schritt, dessen Meldung nicht mehr ankam.
            assert!(xp == last || xp == last + 1, "{xp} statt {last}");
        }
    }

    #[test]
    #[ignore = "Messung"]
    fn speed_with_many_members() {
        let dir = Folder::new();
        let (mut db, _) = Db::open(&dir.db()).unwrap();
        let users = |xp: u64| {
            let score = |user: u64| json!({"xp": if user == 1 { xp } else { user }, "messages": 3, "voice": 4});
            let all = (1..=50_000u64).map(|u| ((u + 10u64.pow(17)).to_string(), score(u)));
            Value::Object(all.collect())
        };
        let mut timed = |name: &str, xp: u64| {
            let changes = Changes {
                all: false,
                parts: vec![level(5, users(xp))],
            };
            let start = Instant::now();
            db.save(&[(bot("a"), changes)]).unwrap();
            println!("{name}: {:?}", start.elapsed());
        };
        timed("50.000 neue Mitglieder", 1);
        timed("eines davon geändert", 2);
        timed("nichts geändert", 2);
        let start = Instant::now();
        db.back_up(0).unwrap();
        println!("Sicherung: {:?}", start.elapsed());
        drop(db);
        let start = Instant::now();
        Db::open(&dir.db()).unwrap();
        println!(
            "Laden: {:?}, {} KB",
            start.elapsed(),
            fs::metadata(dir.db()).unwrap().len() / 1024
        );
    }
}
