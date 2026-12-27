//! Anmeldung am Dashboard: ein Passwort, Sitzungen je Geraet und eine Bremse gegen
//! das Ausprobieren von Passwoertern.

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
use rusqlite::{Connection, OptionalExtension};
use sha2::{Digest, Sha256};
use tokio::sync::Semaphore;

use crate::{discord::kit::now, manager::lock, state};

pub const MIN_PASSWORD: usize = 10;
pub const MAX_PASSWORD: usize = 200;
/// Danach meldet sich ein Geraet neu an.
pub const SESSION: Duration = Duration::from_secs(30 * 86_400);
const MAX_SESSIONS: i64 = 50;

/// So viele Fehlversuche hat eine Adresse, bevor sie warten muss.
const TRIES: u32 = 5;
const PAUSE: Duration = Duration::from_secs(15 * 60);
const MAX_SOURCES: usize = 10_000;
/// Jede Pruefung braucht Zeit und 19 MiB, deshalb laufen nur wenige gleichzeitig.
const CHECKS: usize = 2;
const MAX_WAIT: Duration = Duration::from_secs(5);

pub const SCHEMA: &str = "
CREATE TABLE login (
    one INTEGER PRIMARY KEY CHECK (one = 1),
    hash TEXT NOT NULL
) STRICT;
CREATE TABLE sessions (
    id TEXT PRIMARY KEY,
    created INTEGER NOT NULL
) STRICT;
";

#[derive(Debug, PartialEq)]
pub enum Denied {
    /// Zu kurz, zu lang oder schon vergeben.
    Invalid(String),
    Wrong,
    /// Sekunden bis zum naechsten Versuch.
    Wait(u64),
    Failed,
}

type Result<T> = std::result::Result<T, Denied>;

impl From<rusqlite::Error> for Denied {
    fn from(e: rusqlite::Error) -> Self {
        tracing::error!("Die Anmeldung kommt nicht an die Datenbank: {e}");
        Self::Failed
    }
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

    /// Nur fuer Tests: Passwort und Sitzungen enden mit dem Programm.
    pub fn in_memory() -> Self {
        let db = Connection::open_in_memory().and_then(|db| db.execute_batch(SCHEMA).map(|()| db));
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

    pub async fn has_password(&self) -> Result<bool> {
        self.db(|db| Ok(hash(db)?.is_some())).await
    }

    pub async fn is_signed_in(&self, token: String) -> Result<bool> {
        self.db(move |db| {
            let mut query =
                db.prepare_cached("SELECT 1 FROM sessions WHERE id = ?1 AND created > ?2")?;
            Ok(query.exists((id(&token), oldest()))?)
        })
        .await
    }

    /// Legt das erste Passwort fest und meldet gleich an.
    pub async fn set_up(&self, password: String) -> Result<String> {
        check_length(&password)?;
        let new = self.hash(password).await?;
        self.db(move |db| {
            let tx = db.transaction()?;
            let done = tx.execute("INSERT OR IGNORE INTO login VALUES (1, ?1)", [new])?;
            if done == 0 {
                return Err(Denied::Invalid("Es gibt schon ein Passwort.".into()));
            }
            let token = add_session(&tx)?;
            tx.commit()?;
            Ok(token)
        })
        .await
    }

    pub async fn sign_in(&self, source: &str, password: String) -> Result<String> {
        self.verify(source, password).await?;
        self.db(|db| {
            let tx = db.transaction()?;
            let token = add_session(&tx)?;
            tx.commit()?;
            Ok(token)
        })
        .await
    }

    /// Alle anderen Geraete sind danach abgemeldet, dieses bekommt eine neue Sitzung.
    pub async fn change(&self, source: &str, old: String, new: String) -> Result<String> {
        check_length(&new)?;
        self.verify(source, old).await?;
        let new = self.hash(new).await?;
        self.db(move |db| {
            let tx = db.transaction()?;
            tx.execute("UPDATE login SET hash = ?1", [new])?;
            tx.execute("DELETE FROM sessions", [])?;
            let token = add_session(&tx)?;
            tx.commit()?;
            Ok(token)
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

    pub async fn sign_out_everywhere(&self) -> Result<()> {
        self.db(|db| {
            db.execute("DELETE FROM sessions", [])?;
            Ok(())
        })
        .await
    }

    async fn verify(&self, source: &str, password: String) -> Result<()> {
        self.count(source, Instant::now())?;
        let stored = self.db(|db| hash(db)).await?;
        let right = match stored {
            // Ueberlange Eingaben kosten sonst Rechenzeit.
            Some(stored) if password.chars().count() <= MAX_PASSWORD => {
                self.compute(move || {
                    let stored = PasswordHash::new(&stored).map_err(|_| Denied::Failed)?;
                    let password = password.as_bytes();
                    Ok(Argon2::default().verify_password(password, &stored).is_ok())
                })
                .await?
            }
            _ => false,
        };
        if !right {
            tracing::warn!("Anmeldung mit falschem Passwort von {source}");
            return Err(Denied::Wrong);
        }
        lock(&self.tries).remove(source);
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

/// Entfernt Passwort und Sitzungen. Danach laesst sich auf dem Geraet selbst ein neues
/// festlegen. Wer diese Datei schreiben darf, kaeme ohnehin an alles.
pub fn reset(file: &Path) -> std::result::Result<(), state::Error> {
    if !file.exists() {
        let text = format!("Unter {file:?} gibt es keine Datenbank.");
        return Err(state::Error::Other(text));
    }
    let mut db = state::connect(file)?;
    let tx = db.transaction()?;
    tx.execute("DELETE FROM login", [])?;
    tx.execute("DELETE FROM sessions", [])?;
    tx.commit()?;
    Ok(())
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
    Err(Denied::Invalid(format!(
        "Das Passwort braucht {MIN_PASSWORD} bis {MAX_PASSWORD} Zeichen."
    )))
}

fn hash(db: &Connection) -> Result<Option<String>> {
    let mut query = db.prepare_cached("SELECT hash FROM login")?;
    Ok(query.query_row([], |r| r.get(0)).optional()?)
}

fn oldest() -> i64 {
    (now() - SESSION.as_secs().min(now())) as i64
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// In der Datenbank steht nur diese Pruefsumme. Wer sie liest, kann sich damit nicht anmelden.
fn id(token: &str) -> String {
    hex(&Sha256::digest(token.as_bytes()))
}

fn add_session(db: &Connection) -> Result<String> {
    let mut bytes = [0; 32];
    OsRng
        .try_fill_bytes(&mut bytes)
        .map_err(|_| Denied::Failed)?;
    let token = hex(&bytes);
    db.execute("DELETE FROM sessions WHERE created <= ?1", [oldest()])?;
    db.execute(
        "DELETE FROM sessions WHERE id NOT IN
         (SELECT id FROM sessions ORDER BY created DESC, rowid DESC LIMIT ?1)",
        [MAX_SESSIONS - 1],
    )?;
    db.execute(
        "INSERT INTO sessions VALUES (?1, ?2)",
        (id(&token), now() as i64),
    )?;
    Ok(token)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PASSWORD: &str = "ein langes Passwort";

    #[tokio::test]
    async fn one_password_many_sessions() {
        let auth = Auth::in_memory();
        assert!(!auth.has_password().await.unwrap());
        assert_eq!(
            auth.sign_in("a", String::new()).await,
            Err(Denied::Wrong),
            "ohne Passwort kommt niemand hinein"
        );
        for bad in ["kurz", &"x".repeat(201)] {
            let result = auth.set_up(bad.into()).await;
            assert!(matches!(result, Err(Denied::Invalid(_))));
        }
        let first = auth.set_up(PASSWORD.into()).await.unwrap();
        let again = auth.set_up("noch ein Passwort".into()).await;
        assert!(matches!(again, Err(Denied::Invalid(_))));
        let second = auth.sign_in("a", PASSWORD.into()).await.unwrap();
        assert_ne!(first, second);
        for token in [&first, &second] {
            assert!(auth.is_signed_in(token.clone()).await.unwrap());
        }
        for bad in ["", "abc", &id(&first)] {
            assert!(!auth.is_signed_in(bad.into()).await.unwrap());
        }

        auth.sign_out(first.clone()).await.unwrap();
        assert!(!auth.is_signed_in(first).await.unwrap());
        assert!(auth.is_signed_in(second.clone()).await.unwrap());

        let wrong = auth.change("a", "falsch".into(), "neues Passwort".into());
        assert_eq!(wrong.await, Err(Denied::Wrong));
        let third = auth.change("a", PASSWORD.into(), "neues Passwort".into());
        let third = third.await.unwrap();
        assert!(!auth.is_signed_in(second).await.unwrap());
        assert!(auth.is_signed_in(third.clone()).await.unwrap());
        let old = auth.sign_in("a", PASSWORD.into()).await;
        assert_eq!(old, Err(Denied::Wrong));

        auth.sign_out_everywhere().await.unwrap();
        assert!(!auth.is_signed_in(third).await.unwrap());
    }

    #[tokio::test]
    async fn nothing_readable_is_stored_and_old_sessions_end() {
        let auth = Auth::in_memory();
        let token = auth.set_up(PASSWORD.into()).await.unwrap();
        {
            let db = lock(&auth.db);
            let text: String = db
                .query_row(
                    "SELECT hash || (SELECT id FROM sessions) FROM login",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert!(text.starts_with("$argon2id$"), "{text}");
            assert!(!text.contains(PASSWORD) && !text.contains(&token));
            db.execute("UPDATE sessions SET created = ?1", [oldest()])
                .unwrap();
        }
        assert!(!auth.is_signed_in(token).await.unwrap());

        for _ in 0..MAX_SESSIONS + 5 {
            add_session(&lock(&auth.db)).unwrap();
        }
        let count = "SELECT count(*) FROM sessions";
        let count: i64 = lock(&auth.db).query_row(count, [], |r| r.get(0)).unwrap();
        assert_eq!(count, MAX_SESSIONS);
    }

    #[tokio::test]
    async fn guessing_is_stopped_per_address() {
        let auth = Auth::in_memory();
        auth.set_up(PASSWORD.into()).await.unwrap();
        // Gleichzeitige Versuche zaehlen genauso.
        let all = (0..20).map(|_| auth.sign_in("böse", "geraten 123".into()));
        let all = futures::future::join_all(all).await;
        let checked = all.iter().filter(|r| **r == Err(Denied::Wrong)).count();
        assert_eq!(checked, TRIES as usize);
        // Auch das richtige Passwort hilft dort jetzt nicht, anderswo schon.
        let right = auth.sign_in("böse", PASSWORD.into()).await;
        assert!(matches!(right, Err(Denied::Wait(s)) if s > 800));
        auth.sign_in("ich", PASSWORD.into()).await.unwrap();

        let later = Instant::now() + PAUSE;
        assert_eq!(auth.count("böse", later), Ok(()));
        // Nach einer Anmeldung beginnt das Zaehlen von vorn.
        for _ in 0..3 {
            for _ in 0..TRIES - 1 {
                let wrong = auth.sign_in("ich", "geraten 123".into()).await;
                assert_eq!(wrong, Err(Denied::Wrong));
            }
            auth.sign_in("ich", PASSWORD.into()).await.unwrap();
        }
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
