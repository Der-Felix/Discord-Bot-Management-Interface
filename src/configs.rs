//! Fruehere Einstellungen der Bots und Aenderungen an mehreren auf einmal.
//!
//! Es geht nur um Name, Module und Regeln. Token und API-Schluessel kommen hier nie vor.

use std::sync::Arc;

use rusqlite::{params, Connection, Transaction};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::{
    discord::kit,
    manager::{BotView, Config, ManagerError, Status, MODULES},
};

/// So viele Fassungen bleiben je Bot, die aktuelle zaehlt mit.
pub const KEPT: usize = 30;

/// Ab Fassung 11 der Datenbank. Beim Loeschen eines Bots verschwindet auch sein Verlauf.
pub const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS configs (
    bot TEXT NOT NULL REFERENCES bots (id) ON DELETE CASCADE,
    number INTEGER NOT NULL,
    at INTEGER NOT NULL,
    why TEXT NOT NULL,
    name TEXT NOT NULL,
    modules TEXT NOT NULL,
    rules TEXT NOT NULL,
    PRIMARY KEY (bot, number)
) STRICT;
";

/// Wie eine Fassung entstanden ist.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Why {
    /// Beim Programmstart vorgefunden.
    Found,
    New,
    Edit,
    Restore,
    Copy,
    /// Zusammen mit anderen Bots geaendert.
    Shared,
}

impl Why {
    fn name(self) -> &'static str {
        match self {
            Self::Found => "found",
            Self::New => "new",
            Self::Edit => "edit",
            Self::Restore => "restore",
            Self::Copy => "copy",
            Self::Shared => "shared",
        }
    }

    fn parse(name: &str) -> Self {
        match name {
            "found" => Self::Found,
            "new" => Self::New,
            "restore" => Self::Restore,
            "copy" => Self::Copy,
            "shared" => Self::Shared,
            _ => Self::Edit,
        }
    }
}

/// Eine Fassung. Die Nummern eines Bots steigen und werden nie neu vergeben.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Revision {
    pub number: u64,
    /// Sekunden seit 1970.
    pub at: u64,
    pub why: Why,
    #[serde(flatten)]
    pub config: Config,
}

/// Die aelteste zuerst, die letzte gilt gerade.
pub type History = Arc<Vec<Revision>>;

/// Haelt eine neue Fassung fest, falls sich etwas geaendert hat.
pub(crate) fn push(history: &mut History, config: &Config, why: Why) {
    let last = history.last();
    if last.is_some_and(|last| last.config == *config) {
        return;
    }
    let number = last.map_or(1, |last| last.number + 1);
    let all = Arc::make_mut(history);
    all.push(Revision {
        number,
        at: kit::now(),
        why,
        config: config.clone(),
    });
    let extra = all.len().saturating_sub(KEPT);
    all.drain(..extra);
}

pub(crate) fn load(conn: &Connection, bot: &str) -> rusqlite::Result<History> {
    let mut query = conn.prepare_cached(
        "SELECT number, at, why, name, modules, rules FROM configs WHERE bot = ?1 ORDER BY number",
    )?;
    let mut rows = query.query([bot])?;
    let mut all = vec![];
    while let Some(row) = rows.next()? {
        // Eine unlesbare Fassung fehlt nur im Verlauf, der Bot selbst laeuft weiter.
        let Ok(modules) = serde_json::from_str(&row.get::<_, String>(4)?) else {
            continue;
        };
        all.push(Revision {
            number: row.get::<_, i64>(0)? as u64,
            at: row.get::<_, i64>(1)? as u64,
            why: Why::parse(&row.get::<_, String>(2)?),
            config: Config {
                name: row.get(3)?,
                modules,
                rules: row.get(5)?,
            },
        });
    }
    Ok(Arc::new(all))
}

/// Schreibt, was seit `old` dazukam, und loescht, was zu alt ist. Laeuft im selben Schritt
/// wie die Einstellungen selbst, beides passt also immer zusammen.
pub(crate) fn write(
    tx: &Transaction,
    bot: &str,
    old: &[Revision],
    new: &[Revision],
) -> rusqlite::Result<()> {
    let Some(first) = new.first() else {
        return Ok(());
    };
    if old.first().is_some_and(|old| old.number < first.number) {
        let query = "DELETE FROM configs WHERE bot = ?1 AND number < ?2";
        tx.execute(query, params![bot, first.number as i64])?;
    }
    let known = old.last().map_or(0, |last| last.number);
    for own in new.iter().filter(|own| own.number > known) {
        tx.prepare_cached("INSERT OR REPLACE INTO configs VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)")?
            .execute(params![
                bot,
                own.number as i64,
                own.at as i64,
                own.why.name(),
                own.config.name,
                json!(own.config.modules).to_string(),
                own.config.rules,
            ])?;
    }
    Ok(())
}

/// Was sich aendern soll. Was fehlt, bleibt bei jedem Bot, wie es ist.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Change {
    pub name: Option<String>,
    pub rules: Option<String>,
    /// Genau diese Module, alle anderen aus.
    pub modules: Option<Vec<String>>,
    /// Nur diese einschalten, der Rest bleibt.
    pub add: Vec<String>,
    /// Nur diese ausschalten, der Rest bleibt.
    pub remove: Vec<String>,
}

/// Die Aenderung zusammen mit der Bestaetigung aus der Vorschau.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Order {
    /// Siehe `Plan::tag`.
    pub tag: String,
    pub change: Change,
    pub why: Why,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outcome {
    pub changed: bool,
    /// Der Bot verbindet sich gerade neu.
    pub reconnect: bool,
}

/// Was eine Aenderung bei einem Bot bewirkt.
#[derive(Debug)]
pub struct Plan {
    pub after: Config,
    pub outcome: Outcome,
    /// Pruefsumme von vorher, nachher und ob der Bot laeuft. Stimmt sie beim Schreiben nicht
    /// mehr, geschaehe etwas anderes, als die Vorschau gezeigt hat.
    pub tag: String,
}

impl Change {
    /// Prueft, was nicht vom Bot abhaengt.
    pub fn check(&self) -> Result<(), ManagerError> {
        let invalid = |text: &str| Err(ManagerError::Invalid(text.into()));
        let single = !self.add.is_empty() || !self.remove.is_empty();
        if self.name.is_none() && self.rules.is_none() && self.modules.is_none() && !single {
            return invalid("Wähle zuerst aus, was sich ändern soll.");
        }
        if self.modules.is_some() && single || self.add.iter().any(|m| self.remove.contains(m)) {
            return invalid("Diese Angaben zu den Modulen widersprechen sich.");
        }
        let modules = self.modules.iter().flatten();
        let modules: Vec<_> = modules.chain(&self.add).chain(&self.remove).collect();
        let modules: Vec<_> = modules.into_iter().cloned().collect();
        let (name, rules) = (self.name.as_deref(), self.rules.as_deref());
        Config::parse(name.unwrap_or("Bot"), &modules, rules.unwrap_or_default()).map(drop)
    }

    pub fn plan(&self, now: &Config, status: Status) -> Result<Plan, ManagerError> {
        self.check()?;
        let mut modules = self.modules.as_ref().unwrap_or(&now.modules).clone();
        modules.extend(self.add.iter().cloned());
        modules.retain(|module| !self.remove.contains(module));
        let name = self.name.as_ref().unwrap_or(&now.name);
        let rules = self.rules.as_ref().unwrap_or(&now.rules);
        let after = Config::parse(name, &modules, rules)?;
        let running = !matches!(status, Status::Stopped | Status::Error);
        let sum = Sha256::digest(json!([now, after, running]).to_string());
        Ok(Plan {
            outcome: Outcome {
                changed: after != *now,
                reconnect: running && after.modules != now.modules,
            },
            tag: sum.iter().map(|byte| format!("{byte:02x}")).collect(),
            after,
        })
    }
}

impl From<&BotView> for Config {
    fn from(bot: &BotView) -> Self {
        Self {
            name: bot.name.clone(),
            modules: bot.modules.clone(),
            rules: bot.rules.clone(),
        }
    }
}

/// Zwischen Vorschau und Schreiben kam etwas dazwischen.
pub(crate) fn outdated() -> ManagerError {
    ManagerError::Conflict(
        "Der Bot wurde seit der Vorschau geändert, gestartet oder gestoppt. Sieh dir eine neue Vorschau an."
            .into(),
    )
}

/// Die Fassungen zum Anzeigen, die neueste zuerst. Module, die es nicht mehr gibt, lassen sich
/// nicht wiederherstellen und fehlen.
pub fn shown(history: &[Revision]) -> Vec<Revision> {
    let mut all: Vec<_> = history.iter().rev().cloned().collect();
    for own in &mut all {
        let modules = &mut own.config.modules;
        modules.retain(|module| MODULES.contains(&module.as_str()));
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(name: &str, modules: &[&str], rules: &str) -> Config {
        let modules: Vec<_> = modules.iter().map(|m| m.to_string()).collect();
        Config::parse(name, &modules, rules).unwrap()
    }

    fn change(value: serde_json::Value) -> Change {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn only_real_changes_count_and_the_oldest_disappear() {
        let mut all = History::default();
        push(&mut all, &config("a", &[], ""), Why::New);
        let before = all.clone();
        push(&mut all, &config("a", &[], ""), Why::Edit);
        assert_eq!(all.len(), 1);
        for n in 0..KEPT + 5 {
            push(&mut all, &config(&format!("b{n}"), &[], ""), Why::Edit);
        }
        assert_eq!(all.len(), KEPT);
        assert_eq!((all[0].number, all[KEPT - 1].number), (7, 36));
        assert_eq!(before.len(), 1, "der gespeicherte Stand bleibt");
    }

    #[test]
    fn a_change_touches_only_what_it_names() {
        let now = config("Nova", &["ping", "music"], "Nett sein");
        let plan = |value| change(value).plan(&now, Status::Online).unwrap();
        let some = plan(json!({"add": ["levels"], "remove": ["music", "poll"]}));
        assert_eq!(some.after, config("Nova", &["ping", "levels"], "Nett sein"));
        assert!(some.outcome.changed && some.outcome.reconnect);
        let rules = plan(json!({"rules": " Neu "}));
        assert_eq!(rules.after, config("Nova", &["ping", "music"], "Neu"));
        assert!(rules.outcome.changed && !rules.outcome.reconnect);
        let same = plan(json!({"modules": ["music", "ping"]}));
        assert!(!same.outcome.changed && !same.outcome.reconnect);
        // Gestoppt verbindet sich nichts neu, und die Bestätigung gilt nur für das Gezeigte.
        let all = change(json!({"modules": []}));
        let (on, off) = (Status::Online, Status::Stopped);
        let (on, off) = (all.plan(&now, on).unwrap(), all.plan(&now, off).unwrap());
        assert!(on.outcome.reconnect && !off.outcome.reconnect);
        assert_ne!(on.tag, off.tag);
        assert_ne!(on.tag, some.tag);
    }

    #[test]
    fn empty_contradicting_and_unknown_changes_are_refused() {
        for bad in [
            json!({}),
            json!({"modules": [], "add": ["ping"]}),
            json!({"add": ["ping"], "remove": ["ping"]}),
            json!({"remove": ["gibt-es-nicht"]}),
            json!({"name": " "}),
            json!({"rules": "x".repeat(4001)}),
        ] {
            let result = change(bad.clone()).check();
            assert!(matches!(result, Err(ManagerError::Invalid(_))), "{bad}");
        }
        for secret in ["token", "ai_key", "presence"] {
            assert!(serde_json::from_value::<Change>(json!({ secret: "x" })).is_err());
        }
    }
}
