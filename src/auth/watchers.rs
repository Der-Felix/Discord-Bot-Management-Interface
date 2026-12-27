//! Schluessel fuer die Ueberwachung. Sie duerfen nur lesen, wie es dem Dashboard geht.

use std::time::{Duration, Instant};

use serde::Serialize;

use super::{accounts::found, id, invalid, random, Auth, Result};
use crate::{discord::kit::now, manager::lock};

const MAX_WATCHERS: i64 = 20;
const HOUR: Duration = Duration::from_secs(3600);

#[derive(Debug, Serialize)]
pub struct Watcher {
    pub id: String,
    pub name: String,
    pub created: i64,
    pub used: Option<i64>,
}

impl Auth {
    pub async fn watchers(&self) -> Result<Vec<Watcher>> {
        self.db(|db| {
            let query = "SELECT id, name, created, used FROM watchers ORDER BY created, name";
            let mut query = db.prepare_cached(query)?;
            let all = query.query_map([], |r| {
                Ok(Watcher {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    created: r.get(2)?,
                    used: r.get(3)?,
                })
            })?;
            Ok(all.collect::<rusqlite::Result<_>>()?)
        })
        .await
    }

    /// Liefert den Schluessel. Gespeichert ist nur seine Pruefsumme.
    pub async fn add_watcher(&self, name: &str) -> Result<String> {
        let name = name.trim().to_owned();
        if !(1..=40).contains(&name.chars().count()) || name.chars().any(char::is_control) {
            return invalid("Der Name braucht 1 bis 40 Zeichen.");
        }
        self.change(move |tx| {
            let count: i64 = tx.query_row("SELECT count(*) FROM watchers", [], |r| r.get(0))?;
            if count >= MAX_WATCHERS {
                return invalid(format!(
                    "Mehr als {MAX_WATCHERS} Zugänge sind nicht möglich."
                ));
            }
            let token = format!("bmi_{}", random()?);
            let query = "INSERT INTO watchers VALUES (?1, ?2, ?3, NULL)";
            tx.execute(query, (id(&token), name, now() as i64))?;
            Ok(token)
        })
        .await
    }

    pub async fn remove_watcher(&self, watcher: String) -> Result<()> {
        self.db(move |db| found(db.execute("DELETE FROM watchers WHERE id = ?1", [watcher])?))
            .await
    }

    pub async fn is_watcher(&self, token: String) -> Result<bool> {
        self.db(move |db| {
            let query = "UPDATE watchers SET used = ?2 WHERE id = ?1";
            Ok(db.execute(query, (id(&token), now() as i64))? > 0)
        })
        .await
    }

    /// Falsche Passwoerter in der letzten Stunde.
    pub fn failures(&self) -> usize {
        let now = Instant::now();
        let failed = lock(&self.failed);
        let recent = failed.iter().filter(|at| now.duration_since(**at) < HOUR);
        recent.count()
    }
}
