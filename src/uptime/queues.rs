//! Links, mit denen Gaeste ohne Konto die Musik eines Servers sehen oder steuern.
//!
//! Alle gueltigen Links liegen im Speicher. Wer einen falschen ausprobiert, erreicht nie
//! die Datenbank.

use std::{collections::HashMap, sync::Arc};

use rusqlite::{params, Transaction};
use serde::{Deserialize, Serialize};

use super::{feeds::tidy, invalid, Error, Monitor, Result};
use crate::{auth, discord::kit::now, manager::lock};

/// Neu in Fassung 10. `id` ist die Pruefsumme des Schluessels, der Schluessel selbst steht
/// nirgends.
pub const SCHEMA: &str = "
CREATE TABLE queues (
    id TEXT PRIMARY KEY,
    bot TEXT NOT NULL,
    server TEXT NOT NULL,
    name TEXT NOT NULL,
    level TEXT NOT NULL,
    listed INTEGER NOT NULL,
    created INTEGER NOT NULL,
    ends INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
";

const MAX_LINKS: i64 = 10;
const MAX_NAME: usize = 40;
const MAX_DAYS: u32 = 365;

/// Was ein Link erlaubt, jede Stufe auch alles davor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// Nur ansehen.
    Look,
    /// Titel wuenschen.
    Wish,
    /// Pause, ueberspringen, mischen und entfernen.
    Steer,
}

impl Level {
    fn name(self) -> &'static str {
        match self {
            Self::Look => "look",
            Self::Wish => "wish",
            Self::Steer => "steer",
        }
    }

    fn parse(name: &str) -> Self {
        match name {
            "steer" => Self::Steer,
            "wish" => Self::Wish,
            _ => Self::Look,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Link {
    /// Bei einem Link auf der Statusseite zugleich der Zugang, sonst nur sein Name hier.
    pub id: String,
    #[serde(skip)]
    pub bot: String,
    #[serde(skip)]
    pub server: String,
    pub name: String,
    pub level: Level,
    /// Steht fuer alle Besucher auf der Statusseite.
    pub listed: bool,
    pub ends: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewLink {
    pub name: String,
    pub level: Level,
    pub days: u32,
    #[serde(default)]
    pub listed: bool,
}

pub(super) type Links = HashMap<String, Arc<Link>>;

pub(super) fn all(tx: &Transaction, now: u64) -> Result<Links> {
    tx.execute("DELETE FROM queues WHERE ends <= ?1", [now as i64])?;
    let query = "SELECT id, bot, server, name, level, listed, ends FROM queues";
    let mut query = tx.prepare_cached(query)?;
    let all = query.query_map([], |r| {
        let link = Link {
            id: r.get(0)?,
            bot: r.get(1)?,
            server: r.get(2)?,
            name: r.get(3)?,
            level: Level::parse(&r.get::<_, String>(4)?),
            listed: r.get(5)?,
            ends: r.get(6)?,
        };
        Ok((link.id.clone(), Arc::new(link)))
    })?;
    Ok(all.collect::<rusqlite::Result<_>>()?)
}

/// Der Link, den ein Bot auf der Statusseite zeigt: der neueste, der am laengsten gilt.
pub(super) fn listed(links: &Links, bot: &str) -> Option<String> {
    let own = links.values().filter(|link| link.listed && link.bot == bot);
    own.max_by_key(|link| (link.ends, &link.id))
        .map(|link| link.id.clone())
}

impl Monitor {
    /// Der Link zu einem Schluessel. Nur wer auf der Statusseite steht, geht auch ohne.
    pub fn queue(&self, key: &str) -> Option<Arc<Link>> {
        if key.len() != 64 {
            return None;
        }
        let find = |id: &str| lock(&self.queues).get(id).cloned();
        let link = match find(&auth::id(key)) {
            Some(link) => link,
            None => find(key).filter(|link| link.listed && self.is_shown(&link.bot))?,
        };
        (link.ends > now() as i64).then_some(link)
    }

    /// Die Links eines Servers, die neuesten zuerst.
    pub fn queues_of(&self, bot: &str, server: &str) -> Vec<Arc<Link>> {
        let links = lock(&self.queues);
        let own = links.values();
        let own = own.filter(|link| link.bot == bot && link.server == server);
        let mut own: Vec<_> = own.cloned().collect();
        own.sort_by(|a, b| (b.ends, &b.id).cmp(&(a.ends, &a.id)));
        own
    }

    /// Liefert den Schluessel. Bei einem Link auf der Statusseite ist das seine Nummer.
    pub async fn add_queue(&self, bot: &str, server: &str, new: NewLink) -> Result<String> {
        let name = tidy(&new.name, "Der Name", 1, MAX_NAME)?.replace('\n', " ");
        if !(1..=MAX_DAYS).contains(&new.days) {
            return invalid(format!("Ein Link gilt 1 bis {MAX_DAYS} Tage."));
        }
        if new.listed && new.level == Level::Steer {
            return invalid(
                "Auf der Statusseite dürfen Besucher nur zuschauen oder Titel wünschen. Zum \
                 Steuern nimmst du einen Link, den du selbst weitergibst.",
            );
        }
        let bot = self.find(bot).await?.id;
        let key = auth::random().map_err(|_| Error::Failed)?;
        let (id, server) = (auth::id(&key), server.to_owned());
        let key = if new.listed { id.clone() } else { key };
        self.change(move |tx| {
            let query = "SELECT count(*) FROM queues WHERE bot = ?1 AND server = ?2 AND ends > ?3";
            let at = now() as i64;
            let count: i64 = tx.query_row(query, params![bot, server, at], |r| r.get(0))?;
            if count >= MAX_LINKS {
                return invalid(format!(
                    "Mehr als {MAX_LINKS} Links je Server sind nicht möglich. Lösche zuerst einen."
                ));
            }
            let ends = at + i64::from(new.days) * 86_400;
            let level = new.level.name();
            tx.execute(
                "INSERT INTO queues VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![id, bot, server, name, level, new.listed, at, ends],
            )?;
            Ok(())
        })
        .await?;
        self.refresh(now()).await;
        Ok(key)
    }

    pub async fn remove_queue(&self, bot: &str, server: &str, id: &str) -> Result<()> {
        let own = (bot.to_owned(), server.to_owned(), id.to_owned());
        self.change(move |tx| {
            let query = "DELETE FROM queues WHERE bot = ?1 AND server = ?2 AND id = ?3";
            match tx.execute(query, own)? {
                0 => Err(Error::Missing),
                _ => Ok(()),
            }
        })
        .await?;
        // Sofort, auch wenn das Auffrischen gleich scheitert.
        lock(&self.queues).remove(id);
        self.refresh(now()).await;
        Ok(())
    }
}
