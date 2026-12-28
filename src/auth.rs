//! Anmeldung am Dashboard: Konten, Sitzungen je Geraet und eine Bremse gegen das
//! Ausprobieren von Passwoertern. Wer was darf, steht in `accounts`.

mod accounts;
mod groups;
mod guests;
mod mails;
pub mod passkey;
pub mod password;
mod personal;
pub mod second;
mod sessions;
pub mod tastes;
mod watchers;

use std::{
    collections::{HashMap, VecDeque},
    net::IpAddr,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

use argon2::password_hash::{phc::PasswordHash, PasswordHasher, PasswordVerifier};
use rand::{rngs::OsRng, TryRngCore};
use rusqlite::{Connection, OptionalExtension, Transaction};
use sha2::{Digest, Sha256};
use tokio::sync::Semaphore;

use accounts::name_of;
pub use accounts::{Account, Entry, Invite, Level, NewInvite, NewRights, Rights, MAX_OWN_BOTS};
pub use groups::{Group, NewGroup};
pub use guests::{Application, Guest, NewApplication, Visitor, AWAY, GUEST};
pub use mails::{Contact, Mailer, NewMailer, Notice};
use password::{argon, Lookup, COST, NOBODY};
pub use password::{MAX_PASSWORD, MIN_PASSWORD};
pub use sessions::{Limits, Seat, KNOWN};
pub use watchers::Watcher;

use crate::{discord::kit::now, mail, manager::lock, state};

const MIN_NAME: usize = 2;
const MAX_NAME: usize = 32;
/// Danach meldet sich ein Geraet neu an, auch wenn es ständig benutzt wird.
pub const SESSION: Duration = Duration::from_secs(7 * 86_400);
/// So lange nach dem Anmelden gehen heikle Aktionen ohne erneute Bestaetigung.
pub const PROVEN: u64 = 10 * 60;
/// Je Konto.
const MAX_SESSIONS: i64 = 50;

/// So viele Fehlversuche hat eine Adresse, bevor sie warten muss.
const TRIES: u32 = 5;
/// Und von einem ganzen /48-Netz. Das bekommt bei IPv6 jeder geschenkt.
const TRIES_WIDE: u32 = 50;
const PAUSE: Duration = Duration::from_secs(15 * 60);
const MAX_SOURCES: usize = 10_000;
/// Mehr Fehlversuche zaehlt die Ueberwachung nicht.
const MAX_FAILED: usize = 10_000;
/// Ab hier wartet ein Name nach jedem Fehlversuch doppelt so lange, egal von wo er kommt.
const FREE: u32 = 5;
const FIRST_WAIT: u64 = 30;
const LONGEST_WAIT: u64 = 3600;
/// Versuche von dem Geraet, auf dem das Programm laeuft. Fuer sie gilt die Sperre eines
/// Namens nicht, sonst koennte ein Fremder den Besitzer aussperren.
pub const HERE: &str = "diesem Gerät";
/// Jede Pruefung braucht Zeit und 64 MiB, deshalb laufen nur wenige gleichzeitig.
fn checks() -> usize {
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    (cores / 2).clamp(2, 4)
}
const MAX_WAIT: Duration = Duration::from_secs(5);
/// Neu in Fassung 6. Gilt fuer neue Datenbanken genauso.
pub const SCHEMA_6: &str = include_str!("auth/schema.sql");
/// Neu in Fassung 7: Gaeste mit einem Discord-Konto.
pub const SCHEMA_7: &str = include_str!("auth/schema_7.sql");
/// Neu in Fassung 8: Datenschutz und Sicherungen an einem zweiten Ort.
pub const SCHEMA_8: &str = include_str!("auth/schema_8.sql");
/// Neu in Fassung 9: Regeln fuer Passwoerter und eigene Einstellungen je Konto.
pub const SCHEMA_9: &str = include_str!("auth/schema_9.sql");

/// Ohne `hash` ist das alte Passwort geloescht und das neue noch nicht gesetzt.
/// `rights.bot` verweist absichtlich nicht auf `bots`: Dort steht ein neuer Bot erst
/// nach dem naechsten Speichern.
pub const SCHEMA: &str = "
CREATE TABLE accounts (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    key TEXT NOT NULL UNIQUE,
    hash TEXT,
    admin INTEGER NOT NULL,
    bots INTEGER NOT NULL,
    created INTEGER NOT NULL
) STRICT;
CREATE TABLE sessions (
    id TEXT PRIMARY KEY,
    account TEXT NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    created INTEGER NOT NULL
) STRICT;
CREATE TABLE invites (
    id TEXT PRIMARY KEY,
    account TEXT UNIQUE REFERENCES accounts (id) ON DELETE CASCADE,
    admin INTEGER NOT NULL,
    bots INTEGER NOT NULL,
    expires INTEGER NOT NULL
) STRICT;
CREATE TABLE rights (
    account TEXT NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    bot TEXT NOT NULL,
    level INTEGER NOT NULL,
    PRIMARY KEY (account, bot)
) STRICT, WITHOUT ROWID;
CREATE TABLE history (
    at INTEGER NOT NULL,
    who TEXT NOT NULL,
    bot TEXT NOT NULL,
    what TEXT NOT NULL
) STRICT;
";

/// 0.4.0 kannte nur ein Passwort fuer alle. Daraus wird das Konto `admin`.
pub fn migrate(tx: &Transaction) -> rusqlite::Result<()> {
    tx.execute_batch("DROP TABLE sessions")?;
    tx.execute_batch(SCHEMA)?;
    tx.execute(
        "INSERT INTO accounts (id, name, key, hash, admin, bots, created) SELECT ?1, 'admin', 'admin', hash, 1, 0, ?2 FROM login",
        (new_id(), now() as i64),
    )?;
    tx.execute_batch("DROP TABLE login")
}

#[derive(Debug, PartialEq)]
pub enum Denied {
    /// Zu kurz, zu lang, schon vergeben oder nicht erlaubt.
    Invalid(String),
    Wrong,
    /// Das Passwort stimmt, es fehlt noch der Code aus der App.
    Second,
    Code,
    /// Das gesuchte Konto oder die Einladung gibt es nicht (mehr).
    Missing,
    /// Gesperrt oder abgelaufen. Das erfaehrt nur, wer sich richtig ausgewiesen hat.
    Blocked,
    /// Dafuer reicht das Recht nicht.
    Forbidden(&'static str),
    /// Sekunden bis zum naechsten Versuch.
    Wait(u64),
    /// Ein fremder Dienst antwortet nicht.
    Unavailable(&'static str),
    Failed,
}

fn invalid<T>(text: impl Into<String>) -> Result<T> {
    Err(Denied::Invalid(text.into()))
}

type Result<T> = std::result::Result<T, Denied>;

impl From<rusqlite::Error> for Denied {
    fn from(e: rusqlite::Error) -> Self {
        tracing::error!("Die Anmeldung kommt nicht an die Datenbank: {e}");
        Self::Failed
    }
}

/// Das angemeldete Konto einer Anfrage.
#[derive(Clone, Debug, PartialEq)]
pub struct Who {
    pub id: String,
    pub name: String,
    pub admin: bool,
    /// So viele eigene Bots darf es anlegen, auch durch Gruppen. Fuer Admins ohne Bedeutung.
    pub bots: u32,
    /// Darf Benutzer verwalten, die nicht mehr duerfen als es selbst.
    pub users: bool,
    /// Darf den Verlauf sehen.
    pub history: bool,
    /// Muss zuerst einen zweiten Faktor einrichten.
    pub must: bool,
    /// Muss zuerst ein laengeres Passwort festlegen.
    pub short: bool,
    /// Pruefsumme der Sitzung.
    pub session: String,
    /// Wann sich das Geraet zuletzt ausgewiesen hat.
    pub proven: i64,
    /// Von wo die Anfrage kommt. Das weiss nur `web`.
    pub source: String,
    /// Von welcher Adresse die letzte kam.
    pub latest: String,
}

pub struct Auth {
    db: Arc<Mutex<Connection>>,
    tries: Mutex<HashMap<String, Tries>>,
    /// Fehlversuche je Name, auch fuer Namen, die es nicht gibt.
    names: Mutex<HashMap<String, Tries>>,
    checks: Semaphore,
    /// Von aussen erreichbar: Dann brauchen Konten mit besonderen Rechten zwei Faktoren.
    outside: AtomicBool,
    lookup: Option<Lookup>,
    passkeys: passkey::Challenges,
    /// Der Weg zu Discord fuer Gaeste.
    door: guests::Door,
    /// Verschickt Briefe, im Test der nachgemachte Weg.
    send: mail::Send,
    /// Wie viele Briefe in der letzten Stunde an eine Adresse gingen.
    posted: Mutex<HashMap<String, Tries>>,
    /// Zeitpunkte der letzten Fehlversuche, fuer die Ueberwachung.
    failed: Mutex<VecDeque<Instant>>,
    /// Adresse des Dashboards von aussen, fuer Links in Briefen.
    home: Mutex<Option<String>>,
}

struct Tries {
    count: u32,
    last: Instant,
}

impl Auth {
    /// Nutzt eine eigene Verbindung, damit das Speichern der Bots niemanden aufhaelt.
    pub fn open(file: &Path) -> std::result::Result<Self, state::Error> {
        Ok(Self {
            lookup: Some(password::known_leaks()),
            ..Self::new(state::connect(file)?)
        })
    }

    /// Nur fuer Tests: Konten und Sitzungen enden mit dem Programm.
    pub fn in_memory() -> Self {
        let db = Connection::open_in_memory().and_then(|db| {
            db.execute_batch("PRAGMA foreign_keys = ON")?;
            db.execute_batch(SCHEMA)?;
            db.execute_batch(second::SCHEMA)?;
            db.execute_batch(SCHEMA_6)?;
            db.execute_batch(SCHEMA_7)?;
            db.execute_batch(SCHEMA_8)?;
            db.execute_batch(SCHEMA_9).map(|()| db)
        });
        Self::new(db.expect("SQLite im Arbeitsspeicher"))
    }

    /// Veraendert im Test, was sonst nur die Zeit veraendert.
    #[cfg(test)]
    pub(crate) fn execute(&self, query: &str) {
        lock(&self.db).execute_batch(query).unwrap();
    }

    fn new(db: Connection) -> Self {
        Self {
            db: Arc::new(Mutex::new(db)),
            tries: Mutex::default(),
            names: Mutex::default(),
            checks: Semaphore::new(checks()),
            outside: AtomicBool::new(false),
            lookup: None,
            passkeys: Default::default(),
            door: guests::Door::new(guests::DISCORD),
            send: mail::smtp(),
            posted: Mutex::default(),
            failed: Mutex::default(),
            home: Mutex::default(),
        }
    }

    /// Das Dashboard ist unter dieser Adresse aus dem Internet erreichbar.
    pub fn open_to_outside(&self, home: Option<String>) {
        self.outside.store(home.is_some(), Ordering::Relaxed);
        *lock(&self.home) = home;
    }

    /// Nur fuer Tests.
    pub fn with_mail(mut self, send: mail::Send) -> Self {
        self.send = send;
        self
    }

    async fn db<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut Connection) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let db = self.db.clone();
        let done = tokio::task::spawn_blocking(move || work(&mut lock(&db))).await;
        done.unwrap_or(Err(Denied::Failed))
    }

    /// Alles oder nichts: Bei einem Fehler bleibt die Datenbank, wie sie war.
    async fn change<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Transaction) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        self.db(|db| {
            // Sofort zum Schreiben sperren, damit Pruefung und Aenderung zusammengehoeren.
            let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            let done = work(&tx)?;
            tx.commit()?;
            Ok(done)
        })
        .await
    }

    pub async fn has_accounts(&self) -> Result<bool> {
        self.db(|db| Ok(any_account(db)?)).await
    }

    /// Wer sich hinter einer Sitzung verbirgt und was er mit diesem Bot darf.
    pub async fn who(
        &self,
        token: String,
        bot: Option<String>,
    ) -> Result<Option<(Who, Option<Level>)>> {
        let outside = self.outside.load(Ordering::Relaxed);
        self.db(move |db| {
            let Some(who) = sessions::find(db, id(&token), outside)? else {
                return Ok(None);
            };
            let level = match bot {
                Some(_) if who.admin => Some(Level::Owner),
                Some(bot) => accounts::level(db, &who.id, &bot)?,
                None => None,
            };
            Ok(Some((who, level)))
        })
        .await
    }

    /// Legt das erste Konto an, einen Admin, und meldet gleich an.
    pub async fn set_up(&self, name: String, password: String) -> Result<String> {
        let name = check_name(&name)?;
        self.check_new(&password, &name).await?;
        let hash = self.hash(password).await?;
        self.change(move |tx| {
            if any_account(tx)? {
                return invalid("Es gibt schon ein Konto.");
            }
            let account = add_account(tx, &name, &hash, true, 0)?;
            add_session(tx, &account)
        })
        .await
    }

    #[cfg(test)]
    pub async fn sign_in(
        &self,
        source: &str,
        name: String,
        password: String,
        code: Option<String>,
    ) -> Result<String> {
        self.enter(source, None, name, password, code).await
    }

    /// `mark` erkennt einen Browser wieder, der sich hier schon einmal angemeldet hat.
    /// `Denied::Second`: Das Konto verlangt zusaetzlich einen Code.
    pub async fn enter(
        &self,
        source: &str,
        mark: Option<&str>,
        name: String,
        password: String,
        code: Option<String>,
    ) -> Result<String> {
        let key = key(&name);
        let wanted = (key.clone(), source.to_owned(), mark.map(id));
        let found = self
            .db(move |db| {
                let mut query = db.prepare_cached(
                    "SELECT id, hash, EXISTS (SELECT 1 FROM devices
                     WHERE account = accounts.id AND (source = ?2 OR id = ?3)) FROM accounts WHERE key = ?1",
                )?;
                let found = query.query_row(wanted, |r| {
                    let hash: Option<String> = r.get(1)?;
                    Ok((r.get::<_, String>(0)?, hash, r.get::<_, bool>(2)?))
                });
                Ok(found.optional()?)
            })
            .await?;
        let (account, hash, known) = found.unwrap_or_default();
        self.count(source, Instant::now())?;
        // Wer sich von hier schon angemeldet hat, laesst sich nicht von Fremden aussperren.
        if !known {
            if let Err(wait) = self.count_name(source, &key, Instant::now()) {
                // Ohne Pruefung war es kein Fehlversuch.
                self.forgive(source);
                return Err(wait);
            }
        }
        let old = hash.as_ref().is_some_and(|hash| !hash.starts_with(COST));
        let checked = self.verify(source, hash, password.clone()).await;
        if checked == Err(Denied::Wrong) && self.is_last_free(&key) {
            self.warn_about_guessing(account.clone()).await;
        }
        if matches!(checked, Err(Denied::Wait(_))) && !known {
            // Der Server war ueberlastet und hat das Passwort gar nicht geprueft.
            if let Some(tries) = lock(&self.names).get_mut(&key) {
                tries.count = tries.count.saturating_sub(1);
            }
        }
        checked?;
        lock(&self.names).remove(&key);
        self.note_length(account.clone(), &password).await?;
        if old {
            self.strengthen(account.clone(), password).await?;
        }
        self.with_code(source, account, code, |tx, account| {
            add_session(tx, account)
        })
        .await
    }

    /// Alle anderen Geraete dieses Kontos sind danach abgemeldet, dieses bekommt eine
    /// neue Sitzung.
    pub async fn change_password(
        &self,
        source: &str,
        account: String,
        old: String,
        new: String,
    ) -> Result<String> {
        let whose = account.clone();
        let name = self.db(move |db| name_of(db, &whose)).await?;
        self.check_password(source, &account, old.clone()).await?;
        if old == new {
            return invalid("Das neue Passwort ist dasselbe wie das bisherige.");
        }
        self.check_new(&new, &name).await?;
        let new = self.hash(new).await?;
        self.change(move |tx| {
            set_password(tx, &account, Some(&new))?;
            add_session(tx, &account)
        })
        .await
    }

    /// Speichert ein Passwort neu, das noch mit schwaecheren Werten gesichert war.
    async fn strengthen(&self, account: String, password: String) -> Result<()> {
        let hash = self.hash(password).await?;
        self.db(move |db| {
            let query = "UPDATE accounts SET hash = ?2 WHERE id = ?1";
            db.execute(query, [account, hash])?;
            Ok(())
        })
        .await
    }

    pub async fn sign_out(&self, token: String) -> Result<()> {
        self.db(move |db| {
            db.execute("DELETE FROM sessions WHERE id = ?1", [id(&token)])?;
            Ok(())
        })
        .await
    }

    pub async fn sign_out_everywhere(&self, account: String) -> Result<()> {
        self.db(move |db| {
            db.execute("DELETE FROM sessions WHERE account = ?1", [account])?;
            Ok(())
        })
        .await
    }

    async fn check_password(&self, source: &str, account: &str, password: String) -> Result<()> {
        let id = account.to_owned();
        let hash = self
            .db(move |db| {
                let query = "SELECT hash FROM accounts WHERE id = ?1";
                Ok(db.query_row(query, [id], |r| r.get(0)).optional()?)
            })
            .await?;
        self.count(source, Instant::now())?;
        self.verify(source, hash.flatten(), password).await
    }

    /// Den Versuch muss der Aufrufer schon gezaehlt haben.
    async fn verify(&self, source: &str, stored: Option<String>, password: String) -> Result<()> {
        // Ueberlange Eingaben kosten sonst Rechenzeit.
        let right = password.chars().count() <= MAX_PASSWORD
            && self
                .compute(move || {
                    let known = stored.is_some();
                    let stored = stored.as_deref().unwrap_or(NOBODY);
                    let stored = PasswordHash::new(stored).map_err(|_| Denied::Failed)?;
                    let password = password.as_bytes();
                    let same = argon().verify_password(password, &stored).is_ok();
                    Ok(same && known)
                })
                .await
                .inspect_err(|_| self.forgive(source))?;
        if !right {
            tracing::warn!("Anmeldung mit falschem Passwort von {source}");
            {
                let mut failed = lock(&self.failed);
                failed.push_back(Instant::now());
                if failed.len() > MAX_FAILED {
                    failed.pop_front();
                }
            }
            self.note_guessing(source).await;
            return Err(Denied::Wrong);
        }
        self.forgive(source);
        Ok(())
    }

    /// Nur dieser Versuch zaehlt nicht. Sonst koennte jemand mit eigenem Konto die
    /// Bremse immer wieder loesen und dazwischen andere Passwoerter raten.
    fn forgive(&self, source: &str) {
        let mut all = lock(&self.tries);
        for place in [Some(source.to_owned()), wider(source)].iter().flatten() {
            if let Some(tries) = all.get_mut(place) {
                tries.count = tries.count.saturating_sub(1);
            }
        }
    }

    async fn hash(&self, password: String) -> Result<String> {
        self.compute(move || {
            let hash = argon().hash_password(password.as_bytes());
            Ok(hash.map_err(|_| Denied::Failed)?.to_string())
        })
        .await
    }

    async fn compute<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let place = tokio::time::timeout(MAX_WAIT, self.checks.acquire()).await;
        let Ok(Ok(_place)) = place else {
            return Err(Denied::Wait(MAX_WAIT.as_secs()));
        };
        let done = tokio::task::spawn_blocking(work).await;
        done.unwrap_or(Err(Denied::Failed))
    }

    /// Bremst das Raten bei einem Namen, auch wenn es von vielen Adressen kommt. Gezaehlt
    /// wird jeder Name, sonst verriete die Bremse, welche es gibt.
    fn count_name(&self, source: &str, key: &str, now: Instant) -> Result<()> {
        if source == HERE {
            return Ok(());
        }
        let mut all = lock(&self.names);
        // Mehr Zeichen hat kein Name. Laengere duerfen den Speicher nicht fuellen.
        let key: String = key.chars().take(MAX_NAME + 1).collect();
        make_room(&mut all, &key);
        let tries = all.entry(key).or_insert(Tries {
            count: 0,
            last: now,
        });
        let passed = now.duration_since(tries.last).as_secs();
        if passed >= 24 * LONGEST_WAIT {
            tries.count = 0;
        }
        if let Some(more) = tries.count.checked_sub(FREE) {
            let wait = (FIRST_WAIT << more.min(7)).min(LONGEST_WAIT);
            if passed < wait {
                return Err(Denied::Wait(wait - passed));
            }
        }
        tries.count += 1;
        tries.last = now;
        Ok(())
    }

    /// Ob ab dem naechsten Fehlversuch bei diesem Namen gewartet wird.
    fn is_last_free(&self, key: &str) -> bool {
        lock(&self.names).get(key).is_some_and(|t| t.count == FREE)
    }

    /// Zaehlt den Versuch schon vor der Pruefung, sonst kaemen gleichzeitige durch.
    fn count(&self, source: &str, now: Instant) -> Result<()> {
        let mut all = lock(&self.tries);
        let wide = wider(source).map(|wide| (wide, TRIES_WIDE));
        let places = [Some((source.to_owned(), TRIES)), wide];
        for (place, most) in places.iter().flatten() {
            let Some(tries) = all.get_mut(place) else {
                continue;
            };
            let passed = now.duration_since(tries.last);
            if passed >= PAUSE {
                tries.count = 0;
            }
            if tries.count >= *most {
                return Err(Denied::Wait((PAUSE - passed).as_secs().max(1)));
            }
        }
        for (place, _) in places.into_iter().flatten() {
            make_room(&mut all, &place);
            let tries = all.entry(place).or_insert(Tries {
                count: 0,
                last: now,
            });
            tries.count += 1;
            tries.last = now;
        }
        Ok(())
    }
}

/// Ist die Liste voll, faellt der Eintrag mit den wenigsten und aeltesten Versuchen heraus.
/// Neue abzulehnen hiesse, dass ein Angreifer mit vielen Adressen alle anderen aussperrt.
fn make_room(all: &mut HashMap<String, Tries>, new: &str) {
    if all.len() < MAX_SOURCES || all.contains_key(new) {
        return;
    }
    let others = all.iter().filter(|(place, _)| *place != HERE);
    let least = others.min_by_key(|(_, t)| (t.count, t.last));
    if let Some(place) = least.map(|(place, _)| place.clone()) {
        all.remove(&place);
    }
}

/// Das /48-Netz zu einem /64-Netz.
pub fn wider(source: &str) -> Option<String> {
    let parts = source.strip_suffix("::/64")?;
    let (wide, _) = parts.rsplit_once(':')?;
    Some(format!("{wide}::/48"))
}

/// Loescht Passwort und zweiten Faktor eines Kontos, meldet es ueberall ab und liefert Name und
/// Schluessel fuer ein neues. Wer diese Datei schreiben darf, kaeme ohnehin an alles.
pub fn reset(
    file: &Path,
    name: Option<&str>,
) -> std::result::Result<(String, String), state::Error> {
    let other = |text: String| Err(state::Error::Other(text));
    if !file.exists() {
        return other(format!("Unter {file:?} gibt es keine Datenbank."));
    }
    let mut db = state::connect(file)?;
    let tx = db.transaction()?;
    let all: Vec<(String, String)> = tx
        .prepare("SELECT id, name FROM accounts ORDER BY key")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let names: Vec<_> = all.iter().map(|(_, name)| name.as_str()).collect();
    let found = match name {
        Some(name) => all.iter().find(|(_, n)| key(n) == key(name)),
        None if all.len() == 1 => all.first(),
        None => None,
    };
    let Some((account, name)) = found else {
        return other(match names.is_empty() {
            true => "Es gibt noch kein Konto. Öffne das Dashboard und lege das erste an.".into(),
            false => format!("Gib einen dieser Namen dahinter an: {}", names.join(", ")),
        });
    };
    let token = accounts::renew(&tx, account)
        .and_then(|token| second::forget(&tx, account).map(|_| token))
        .map_err(|_| state::Error::Other("Das Konto ließ sich nicht ändern.".into()))?;
    tx.commit()?;
    Ok((name.clone(), token))
}

/// Die genaue Adresse, damit jemand seine eigenen Geraete wiedererkennt.
pub fn address(raw: &str) -> Option<String> {
    let ip = raw.trim().parse::<IpAddr>().ok()?;
    Some(ip.to_canonical().to_string())
}

/// Woher ein Versuch kommt. Bei IPv6 hat ein Anschluss ein ganzes /64-Netz.
pub fn source(address: &str) -> String {
    match address.trim().parse::<IpAddr>().map(|ip| ip.to_canonical()) {
        Ok(IpAddr::V6(ip)) => {
            let [a, b, c, d, ..] = ip.segments();
            format!("{a:x}:{b:x}:{c:x}:{d:x}::/64")
        }
        Ok(ip) => ip.to_string(),
        Err(_) => "unbekannt".into(),
    }
}

fn check_name(name: &str) -> Result<String> {
    let name = name.trim();
    let allowed = |c: char| {
        c.is_alphabetic() && !is_styled(c)
            || c.is_ascii_digit()
            || matches!(c, ' ' | '.' | '_' | '-')
    };
    let fits = (MIN_NAME..=MAX_NAME).contains(&name.chars().count());
    // Im Browser sieht man ein doppeltes Leerzeichen nicht.
    if !fits || !name.chars().all(allowed) || name.contains("  ") {
        return invalid(format!(
            "Der Name braucht {MIN_NAME} bis {MAX_NAME} Zeichen: Buchstaben, Ziffern, einzelne Leerzeichen, Punkt, _ und -."
        ));
    }
    let mut letters = name.chars().filter(|c| c.is_alphabetic()).map(is_latin);
    if letters
        .next()
        .is_some_and(|first| letters.any(|c| c != first))
    {
        return invalid(
            "Mische im Namen keine lateinischen Buchstaben mit anderen Schriften. Sonst sieht er aus wie der eines anderen Kontos.",
        );
    }
    Ok(name.to_owned())
}

fn is_latin(c: char) -> bool {
    matches!(c, 'A'..='Z' | 'a'..='z' | 'ª'..='\u{24f}' | '\u{1e00}'..='\u{1eff}')
}

/// Breite, fette und andere Zierbuchstaben. Sie sehen aus wie die normalen.
fn is_styled(c: char) -> bool {
    matches!(c, 'ª' | 'º' | '\u{2070}'..='\u{218f}' | '\u{2460}'..='\u{24ff}'
        | '\u{fb00}'..='\u{fb06}' | '\u{ff00}'..='\u{ffef}' | '\u{1d400}'..='\u{1d7ff}')
}

/// Groß- und Kleinschreibung zaehlt bei Namen nicht.
fn key(name: &str) -> String {
    name.trim().to_lowercase()
}

fn any_account(db: &Connection) -> rusqlite::Result<bool> {
    db.prepare_cached("SELECT 1 FROM accounts")?.exists([])
}

fn add_account(db: &Connection, name: &str, hash: &str, admin: bool, bots: u32) -> Result<String> {
    let id = new_id();
    let done = db.execute(
        "INSERT INTO accounts (id, name, key, hash, admin, bots, created, seen)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7) ON CONFLICT (key) DO NOTHING",
        (&id, name, key(name), hash, admin, bots, now() as i64),
    )?;
    match done {
        0 => invalid("Diesen Namen gibt es schon."),
        _ => Ok(id),
    }
}

/// Beendet auch alle Sitzungen des Kontos und offene Links fuer ein neues Passwort.
fn set_password(db: &Connection, account: &str, hash: Option<&str>) -> Result<()> {
    // Ein neues Passwort haelt die Regeln schon ein.
    let done = db.execute(
        "UPDATE accounts SET hash = ?2, short = 0 WHERE id = ?1",
        (account, hash),
    )?;
    if done == 0 {
        return Err(Denied::Missing);
    }
    db.execute("DELETE FROM sessions WHERE account = ?1", [account])?;
    db.execute("DELETE FROM invites WHERE account = ?1", [account])?;
    Ok(())
}

fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn oldest() -> i64 {
    (now() - SESSION.as_secs().min(now())) as i64
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn bytes<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0; N];
    OsRng
        .try_fill_bytes(&mut bytes)
        .map_err(|_| Denied::Failed)?;
    Ok(bytes)
}

pub(crate) fn random() -> Result<String> {
    Ok(hex(&bytes::<32>()?))
}

/// In der Datenbank steht nur diese Pruefsumme. Wer sie liest, kann sich damit nicht anmelden.
pub(crate) fn id(token: &str) -> String {
    hex(&Sha256::digest(token.as_bytes()))
}

fn add_session(db: &Connection, account: &str) -> Result<String> {
    sessions::tidy(db)?;
    if sessions::is_blocked(db, account)? {
        return Err(Denied::Blocked);
    }
    let token = random()?;
    db.execute("DELETE FROM sessions WHERE created <= ?1", [oldest()])?;
    db.execute(
        "DELETE FROM sessions WHERE account = ?1 AND id NOT IN
         (SELECT id FROM sessions WHERE account = ?1 ORDER BY created DESC, rowid DESC LIMIT ?2)",
        (account, MAX_SESSIONS - 1),
    )?;
    db.execute(
        "INSERT INTO sessions (id, account, created, seen, proven) VALUES (?1, ?2, ?3, ?3, ?3)",
        (id(&token), account, now() as i64),
    )?;
    let query = "UPDATE accounts SET seen = ?2 WHERE id = ?1";
    db.execute(query, (account, now() as i64))?;
    Ok(token)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PASSWORD: &str = "ein langes Passwort";

    async fn with_admin() -> Auth {
        let auth = Auth::in_memory();
        auth.set_up("Chef".into(), PASSWORD.into()).await.unwrap();
        auth
    }

    async fn enter(auth: &Auth, source: &str, name: &str, password: &str) -> Result<String> {
        auth.sign_in(source, name.into(), password.into(), None)
            .await
    }

    async fn is_signed_in(auth: &Auth, token: &str) -> bool {
        auth.who(token.into(), None).await.unwrap().is_some()
    }

    #[tokio::test]
    async fn one_account_many_sessions() {
        let auth = Auth::in_memory();
        assert!(!auth.has_accounts().await.unwrap());
        let nobody = enter(&auth, "a", "Chef", "").await;
        assert_eq!(
            nobody,
            Err(Denied::Wrong),
            "ohne Konto kommt niemand hinein"
        );
        for (name, bad) in [
            ("Chef", "kurz"),
            ("Chef", &*"x".repeat(201)),
            ("C", PASSWORD),
            ("<b>Chef</b>", PASSWORD),
            (&"x".repeat(33), PASSWORD),
        ] {
            let result = auth.set_up(name.into(), bad.into()).await;
            assert!(matches!(result, Err(Denied::Invalid(_))), "{name} {bad}");
        }
        let first = auth.set_up(" Chef ".into(), PASSWORD.into()).await.unwrap();
        let again = auth.set_up("Zwei".into(), "noch ein Passwort".into()).await;
        assert!(matches!(again, Err(Denied::Invalid(_))));
        let second = enter(&auth, "a", "cHEF", PASSWORD).await.unwrap();
        assert_ne!(first, second);
        let (who, _) = auth.who(second.clone(), None).await.unwrap().unwrap();
        assert_eq!((who.name.as_str(), who.admin), ("Chef", true));
        assert!(is_signed_in(&auth, &first).await);
        for bad in ["", "abc", &id(&first)] {
            assert!(!is_signed_in(&auth, bad).await);
        }

        auth.sign_out(first.clone()).await.unwrap();
        assert!(!is_signed_in(&auth, &first).await);
        assert!(is_signed_in(&auth, &second).await);

        let new = "der Hamster trinkt Tee".to_owned();
        let wrong = auth.change_password("a", who.id.clone(), "falsch".into(), new.clone());
        assert_eq!(wrong.await, Err(Denied::Wrong));
        let third = auth.change_password("a", who.id.clone(), PASSWORD.into(), new);
        let third = third.await.unwrap();
        assert!(!is_signed_in(&auth, &second).await);
        assert!(is_signed_in(&auth, &third).await);
        assert_eq!(
            enter(&auth, "a", "Chef", PASSWORD).await,
            Err(Denied::Wrong)
        );

        auth.sign_out_everywhere(who.id).await.unwrap();
        assert!(!is_signed_in(&auth, &third).await);
    }

    #[tokio::test]
    async fn nothing_readable_is_stored_and_old_sessions_end() {
        let auth = Auth::in_memory();
        let token = auth.set_up("Chef".into(), PASSWORD.into()).await.unwrap();
        let account = auth.who(token.clone(), None).await.unwrap().unwrap().0.id;
        {
            let db = lock(&auth.db);
            let text: String = db
                .query_row(
                    "SELECT hash || (SELECT id FROM sessions) FROM accounts",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            // Unbekannte Namen kosten nur mit denselben Werten gleich viel Zeit.
            assert_eq!((&text[..31], &NOBODY[..31]), (COST, COST));
            assert!(!text.contains(PASSWORD) && !text.contains(&token));
            db.execute("UPDATE sessions SET created = ?1", [oldest()])
                .unwrap();
        }
        assert!(!is_signed_in(&auth, &token).await);

        for _ in 0..MAX_SESSIONS + 5 {
            add_session(&lock(&auth.db), &account).unwrap();
        }
        let count = "SELECT count(*) FROM sessions";
        let count: i64 = lock(&auth.db).query_row(count, [], |r| r.get(0)).unwrap();
        assert_eq!(count, MAX_SESSIONS);
    }

    #[tokio::test]
    async fn guessing_is_stopped_per_address() {
        let auth = with_admin().await;
        // Gleichzeitige Versuche zaehlen genauso, auch mit wechselnden Namen.
        let names = ["Chef", "niemand"];
        let all = (0..20).map(|n| enter(&auth, "böse", names[n % 2], "geraten 123"));
        let all = futures::future::join_all(all).await;
        let checked = all.iter().filter(|r| **r == Err(Denied::Wrong)).count();
        assert_eq!(checked, TRIES as usize);
        // Auch das richtige Passwort hilft dort jetzt nicht, anderswo schon.
        let right = enter(&auth, "böse", "Chef", PASSWORD).await;
        assert!(matches!(right, Err(Denied::Wait(s)) if s > 800));

        // Von vorn: Welche Namen die gleichzeitigen Versuche trafen, ist Zufall, und je Name
        // gibt es eine eigene Bremse.
        let auth = with_admin().await;
        // Richtige Anmeldungen kosten keinen Versuch, geben aber auch keinen zurueck.
        for _ in 0..TRIES - 1 {
            let wrong = enter(&auth, "ich", "Chef", "geraten 123").await;
            assert_eq!(wrong, Err(Denied::Wrong));
            enter(&auth, "ich", "Chef", PASSWORD).await.unwrap();
        }
        enter(&auth, "ich", "Chef", PASSWORD).await.unwrap();
        let wrong = enter(&auth, "ich", "Chef", "geraten 123").await;
        assert_eq!(wrong, Err(Denied::Wrong));
        let blocked = enter(&auth, "ich", "Chef", PASSWORD).await;
        assert!(matches!(blocked, Err(Denied::Wait(_))));
        let later = Instant::now() + PAUSE;
        assert_eq!(auth.count("ich", later), Ok(()));
    }

    #[tokio::test]
    async fn guessing_is_stopped_per_name() {
        let auth = with_admin().await;
        for name in ["Chef", "niemand"] {
            for n in 0..FREE {
                let wrong = enter(&auth, &format!("{name} {n}"), name, "geraten 123").await;
                assert_eq!(wrong, Err(Denied::Wrong));
            }
            // Von einer neuen Adresse und bei einem Namen, den es nicht gibt, genauso.
            let blocked = enter(&auth, "neu", name, PASSWORD).await;
            assert!(matches!(blocked, Err(Denied::Wait(s)) if s <= FIRST_WAIT));
        }
        // Am Geraet selbst kommt der Besitzer trotzdem hinein, danach zaehlt es von vorn.
        enter(&auth, HERE, "Chef", PASSWORD).await.unwrap();
        enter(&auth, "neu", "Chef", PASSWORD).await.unwrap();

        let now = Instant::now();
        let mut waited = 0;
        for _ in 0..FREE + 10 {
            let at = now + Duration::from_secs(waited);
            if let Err(Denied::Wait(more)) = auth.count_name("x", "opfer", at) {
                waited += more;
                let at = now + Duration::from_secs(waited);
                assert_eq!(auth.count_name("x", "opfer", at), Ok(()));
            }
        }
        assert!(waited > 3 * LONGEST_WAIT, "nur {waited} Sekunden");
    }

    #[tokio::test]
    async fn old_hashes_are_renewed_when_signing_in() {
        let auth = with_admin().await;
        let old = argon2::Argon2::default().hash_password(PASSWORD.as_bytes());
        let old = old.unwrap().to_string();
        lock(&auth.db)
            .execute("UPDATE accounts SET hash = ?1", [old])
            .unwrap();
        for _ in 0..2 {
            enter(&auth, "a", "Chef", PASSWORD).await.unwrap();
            let query = "SELECT hash FROM accounts";
            let hash: String = lock(&auth.db).query_row(query, [], |r| r.get(0)).unwrap();
            assert!(hash.starts_with(COST));
        }
    }

    #[test]
    fn many_addresses_do_not_fill_the_memory() {
        let auth = Auth::in_memory();
        let now = Instant::now();
        for n in 0..MAX_SOURCES {
            auth.count(&n.to_string(), now).unwrap();
        }
        // Niemand sperrt mit vielen Adressen alle anderen aus.
        for _ in 0..TRIES {
            assert!(auth.count("neu", now).is_ok());
        }
        for n in 0..100 {
            auth.count(&format!("noch {n}"), now).unwrap();
        }
        assert!(
            auth.count("neu", now).is_err(),
            "Gesperrte bleiben gesperrt"
        );
        assert_eq!(lock(&auth.tries).len(), MAX_SOURCES);
    }

    #[test]
    fn a_whole_network_is_stopped_too() {
        let auth = Auth::in_memory();
        let now = Instant::now();
        let from = |net: u32, n: u32| source(&format!("2001:db8:{net:x}:{n:x}::1"));
        for n in 0..TRIES_WIDE {
            auth.count(&from(1, n), now).unwrap();
        }
        assert!(auth.count(&from(1, 999), now).is_err());
        assert!(auth.count(&from(2, 999), now).is_ok());
        auth.forgive(&from(1, 0));
        assert!(auth.count(&from(1, 999), now).is_ok());
    }

    #[tokio::test]
    async fn known_browsers_are_not_locked_out_and_overload_costs_no_try() {
        let auth = with_admin().await;
        let token = enter(&auth, "zuhause", "Chef", PASSWORD).await.unwrap();
        auth.describe(token, "Firefox/1 Linux", ("zuhause", "zuhause"), "marke")
            .await;
        for n in 0..FREE {
            enter(&auth, &n.to_string(), "Chef", "geraten 123")
                .await
                .unwrap_err();
        }
        let with = |mark| auth.enter("unterwegs", mark, "Chef".into(), PASSWORD.into(), None);
        assert!(matches!(with(None).await, Err(Denied::Wait(_))));
        assert!(matches!(with(Some("falsch")).await, Err(Denied::Wait(_))));
        with(Some("marke")).await.unwrap();

        // Ohne freien Platz wird nicht gerechnet, also zaehlt es auch nicht.
        let all = auth.checks.available_permits() as u32;
        let busy = auth.checks.acquire_many(all).await.unwrap();
        let tries = (0..TRIES + 2).map(|_| enter(&auth, "ich", "Chef", PASSWORD));
        for tried in futures::future::join_all(tries).await {
            assert!(matches!(tried, Err(Denied::Wait(_))));
        }
        drop(busy);
        enter(&auth, "ich", "Chef", PASSWORD).await.unwrap();
    }

    #[test]
    fn addresses_are_grouped_by_connection() {
        assert_eq!(source(" 203.0.113.7 "), "203.0.113.7");
        assert_eq!(source("::ffff:203.0.113.7"), "203.0.113.7");
        assert_eq!(source("2001:db8:1:2:3:4:5:6"), source("2001:db8:1:2::1"));
        assert_ne!(source("2001:db8:1:2::1"), source("2001:db8:1:3::1"));
        assert_eq!(source("<script>"), "unbekannt");
    }
}
