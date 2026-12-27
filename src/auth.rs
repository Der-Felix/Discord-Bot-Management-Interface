//! Anmeldung am Dashboard: Konten, Sitzungen je Geraet und eine Bremse gegen das
//! Ausprobieren von Passwoertern. Wer was darf, steht in `accounts`.

mod accounts;

use std::{
    collections::HashMap,
    net::IpAddr,
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use argon2::{
    password_hash::{phc::PasswordHash, PasswordHasher, PasswordVerifier},
    Argon2,
};
use rand::{rngs::OsRng, TryRngCore};
use rusqlite::{Connection, OptionalExtension, Transaction};
use sha2::{Digest, Sha256};
use tokio::sync::Semaphore;

pub use accounts::{Account, Entry, Invite, Level, MAX_OWN_BOTS};

use crate::{discord::kit::now, manager::lock, state};

pub const MIN_PASSWORD: usize = 10;
pub const MAX_PASSWORD: usize = 200;
const MIN_NAME: usize = 2;
const MAX_NAME: usize = 32;
/// Danach meldet sich ein Geraet neu an.
pub const SESSION: Duration = Duration::from_secs(30 * 86_400);
/// Je Konto.
const MAX_SESSIONS: i64 = 50;

/// So viele Fehlversuche hat eine Adresse, bevor sie warten muss.
const TRIES: u32 = 5;
const PAUSE: Duration = Duration::from_secs(15 * 60);
const MAX_SOURCES: usize = 10_000;
/// Jede Pruefung braucht Zeit und 19 MiB, deshalb laufen nur wenige gleichzeitig.
const CHECKS: usize = 2;
const MAX_WAIT: Duration = Duration::from_secs(5);
/// Passt zu keinem Passwort. Damit dauert ein unbekannter Name so lange wie ein bekannter.
const NOBODY: &str = "$argon2id$v=19$m=19456,t=2,p=1$AAAAAAAAAAAAAAAAAAAAAA\
                      $AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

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
        "INSERT INTO accounts SELECT ?1, 'admin', 'admin', hash, 1, 0, ?2 FROM login",
        (new_id(), now() as i64),
    )?;
    tx.execute_batch("DROP TABLE login")
}

#[derive(Debug, PartialEq)]
pub enum Denied {
    /// Zu kurz, zu lang, schon vergeben oder nicht erlaubt.
    Invalid(String),
    Wrong,
    /// Das gesuchte Konto oder die Einladung gibt es nicht (mehr).
    Missing,
    /// Sekunden bis zum naechsten Versuch.
    Wait(u64),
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
    /// So viele eigene Bots darf es anlegen. Fuer Admins ohne Bedeutung.
    pub bots: u32,
}

pub struct Auth {
    db: Arc<Mutex<Connection>>,
    tries: Mutex<HashMap<String, Tries>>,
    checks: Semaphore,
}

struct Tries {
    count: u32,
    last: Instant,
}

impl Auth {
    /// Nutzt eine eigene Verbindung, damit das Speichern der Bots niemanden aufhaelt.
    pub fn open(file: &Path) -> std::result::Result<Self, state::Error> {
        Ok(Self::new(state::connect(file)?))
    }

    /// Nur fuer Tests: Konten und Sitzungen enden mit dem Programm.
    pub fn in_memory() -> Self {
        let db = Connection::open_in_memory().and_then(|db| {
            db.execute_batch("PRAGMA foreign_keys = ON")?;
            db.execute_batch(SCHEMA).map(|()| db)
        });
        Self::new(db.expect("SQLite im Arbeitsspeicher"))
    }

    fn new(db: Connection) -> Self {
        Self {
            db: Arc::new(Mutex::new(db)),
            tries: Mutex::default(),
            checks: Semaphore::new(CHECKS),
        }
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
        self.db(move |db| {
            let mut query = db.prepare_cached(
                "SELECT a.id, a.name, a.admin, a.bots FROM sessions s JOIN accounts a
                 ON a.id = s.account WHERE s.id = ?1 AND s.created > ?2",
            )?;
            let who = query.query_row((id(&token), oldest()), |r| {
                Ok(Who {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    admin: r.get(2)?,
                    bots: r.get(3)?,
                })
            });
            let Some(who) = who.optional()? else {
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
        check_length(&password)?;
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

    pub async fn sign_in(&self, source: &str, name: String, password: String) -> Result<String> {
        let key = key(&name);
        let found = self
            .db(move |db| {
                let mut query =
                    db.prepare_cached("SELECT id, hash FROM accounts WHERE key = ?1")?;
                let found = query.query_row([key], |r| Ok((r.get::<_, String>(0)?, r.get(1)?)));
                Ok(found.optional()?)
            })
            .await?;
        let (account, hash) = found.unwrap_or_default();
        self.verify(source, hash, password).await?;
        self.change(move |tx| add_session(tx, &account)).await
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
        check_length(&new)?;
        let id = account.clone();
        let hash = self
            .db(move |db| {
                let query = "SELECT hash FROM accounts WHERE id = ?1";
                Ok(db.query_row(query, [id], |r| r.get(0)).optional()?)
            })
            .await?;
        self.verify(source, hash.flatten(), old).await?;
        let new = self.hash(new).await?;
        self.change(move |tx| {
            set_password(tx, &account, Some(&new))?;
            add_session(tx, &account)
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

    async fn verify(&self, source: &str, stored: Option<String>, password: String) -> Result<()> {
        self.count(source, Instant::now())?;
        // Ueberlange Eingaben kosten sonst Rechenzeit.
        let right = password.chars().count() <= MAX_PASSWORD
            && self
                .compute(move || {
                    let known = stored.is_some();
                    let stored = stored.as_deref().unwrap_or(NOBODY);
                    let stored = PasswordHash::new(stored).map_err(|_| Denied::Failed)?;
                    let password = password.as_bytes();
                    let same = Argon2::default().verify_password(password, &stored).is_ok();
                    Ok(same && known)
                })
                .await?;
        if !right {
            tracing::warn!("Anmeldung mit falschem Passwort von {source}");
            return Err(Denied::Wrong);
        }
        // Nur dieser Versuch zaehlt nicht. Sonst koennte jemand mit eigenem Konto die
        // Bremse immer wieder loesen und dazwischen andere Passwoerter raten.
        if let Some(tries) = lock(&self.tries).get_mut(source) {
            tries.count = tries.count.saturating_sub(1);
        }
        Ok(())
    }

    async fn hash(&self, password: String) -> Result<String> {
        self.compute(move || {
            let hash = Argon2::default().hash_password(password.as_bytes());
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

    /// Zaehlt den Versuch schon vor der Pruefung, sonst kaemen gleichzeitige durch.
    fn count(&self, source: &str, now: Instant) -> Result<()> {
        let mut all = lock(&self.tries);
        if all.len() >= MAX_SOURCES {
            all.retain(|_, t| now.duration_since(t.last) < PAUSE);
            if all.len() >= MAX_SOURCES && !all.contains_key(source) {
                return Err(Denied::Wait(PAUSE.as_secs()));
            }
        }
        let tries = all.entry(source.to_owned()).or_insert(Tries {
            count: 0,
            last: now,
        });
        let passed = now.duration_since(tries.last);
        if passed >= PAUSE {
            tries.count = 0;
        }
        if tries.count >= TRIES {
            return Err(Denied::Wait((PAUSE - passed).as_secs().max(1)));
        }
        tries.count += 1;
        tries.last = now;
        Ok(())
    }
}

/// Loescht das Passwort eines Kontos, meldet es ueberall ab und liefert Name und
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
        .map_err(|_| state::Error::Other("Das Konto ließ sich nicht ändern.".into()))?;
    tx.commit()?;
    Ok((name.clone(), token))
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

fn check_length(password: &str) -> Result<()> {
    let length = password.chars().count();
    if (MIN_PASSWORD..=MAX_PASSWORD).contains(&length) {
        return Ok(());
    }
    invalid(format!(
        "Das Passwort braucht {MIN_PASSWORD} bis {MAX_PASSWORD} Zeichen."
    ))
}

fn check_name(name: &str) -> Result<String> {
    let name = name.trim();
    let allowed = |c: char| c.is_alphanumeric() || matches!(c, ' ' | '.' | '_' | '-');
    if (MIN_NAME..=MAX_NAME).contains(&name.chars().count()) && name.chars().all(allowed) {
        return Ok(name.to_owned());
    }
    invalid(format!(
        "Der Name braucht {MIN_NAME} bis {MAX_NAME} Zeichen: Buchstaben, Ziffern, Leerzeichen, Punkt, _ und -."
    ))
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
        "INSERT INTO accounts VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) ON CONFLICT (key) DO NOTHING",
        (&id, name, key(name), hash, admin, bots, now() as i64),
    )?;
    match done {
        0 => invalid("Diesen Namen gibt es schon."),
        _ => Ok(id),
    }
}

/// Beendet auch alle Sitzungen des Kontos und offene Links fuer ein neues Passwort.
fn set_password(db: &Connection, account: &str, hash: Option<&str>) -> Result<()> {
    let done = db.execute(
        "UPDATE accounts SET hash = ?2 WHERE id = ?1",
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

fn random() -> Result<String> {
    let mut bytes = [0; 32];
    OsRng
        .try_fill_bytes(&mut bytes)
        .map_err(|_| Denied::Failed)?;
    Ok(hex(&bytes))
}

/// In der Datenbank steht nur diese Pruefsumme. Wer sie liest, kann sich damit nicht anmelden.
fn id(token: &str) -> String {
    hex(&Sha256::digest(token.as_bytes()))
}

fn add_session(db: &Connection, account: &str) -> Result<String> {
    let token = random()?;
    db.execute("DELETE FROM sessions WHERE created <= ?1", [oldest()])?;
    db.execute(
        "DELETE FROM sessions WHERE account = ?1 AND id NOT IN
         (SELECT id FROM sessions WHERE account = ?1 ORDER BY created DESC, rowid DESC LIMIT ?2)",
        (account, MAX_SESSIONS - 1),
    )?;
    db.execute(
        "INSERT INTO sessions VALUES (?1, ?2, ?3)",
        (id(&token), account, now() as i64),
    )?;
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
        auth.sign_in(source, name.into(), password.into()).await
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

        let new = "neues Passwort".to_owned();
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
            assert_eq!(text[..31], NOBODY[..31]);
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

    #[test]
    fn many_addresses_do_not_fill_the_memory() {
        let auth = Auth::in_memory();
        let now = Instant::now();
        for n in 0..MAX_SOURCES {
            auth.count(&n.to_string(), now).unwrap();
        }
        assert!(auth.count("neu", now).is_err());
        assert!(auth.count("5", now).is_ok());
        assert!(auth.count("neu", now + PAUSE).is_ok());
        assert!(lock(&auth.tries).len() < 10);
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
