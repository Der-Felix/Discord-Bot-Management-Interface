//! Gespeicherter Stand aller Bots in einer Datei.

use std::{io::ErrorKind, path::Path, path::PathBuf};

use serde::{Deserialize, Serialize};
use tokio::fs;

use crate::discord::StoreData;

#[derive(Default, Serialize, Deserialize)]
pub struct State {
    pub bots: Vec<SavedBot>,
}

#[derive(Serialize, Deserialize)]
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
    /// Von Discord bestaetigte Nutzer-ID, der `store` gehoert.
    #[serde(default)]
    pub user_id: Option<u64>,
    /// Beim naechsten Programmstart wieder verbinden.
    #[serde(default)]
    pub running: bool,
    #[serde(default)]
    pub store: StoreData,
}

/// `BOTDECK_STATE` oder `botdeck.json` im Arbeitsordner.
pub fn path() -> PathBuf {
    std::env::var_os("BOTDECK_STATE").map_or_else(|| "botdeck.json".into(), PathBuf::from)
}

/// `BOTDECK_KEY_FILE` oder `botdeck.key` neben dem Stand. Unter Windows ungenutzt.
#[cfg(not(windows))]
pub fn key_path() -> PathBuf {
    std::env::var_os("BOTDECK_KEY_FILE").map_or_else(|| path().with_extension("key"), PathBuf::from)
}

fn beside(file: &Path, suffix: &str) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

/// Eine unlesbare Datei wird beiseitegelegt statt ueberschrieben. `Err`: Das ging
/// nicht, also darf auch nicht gespeichert werden.
pub async fn load(file: &Path) -> std::io::Result<State> {
    let bytes = match fs::read(file).await {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(State::default()),
        Err(e) => return Err(e),
    };
    match serde_json::from_slice(&bytes) {
        Ok(state) => Ok(state),
        Err(_) => {
            let aside = beside(file, &format!(".defekt-{}", uuid::Uuid::new_v4()));
            fs::rename(file, &aside).await?;
            tracing::warn!("Der gespeicherte Stand ist unlesbar und liegt jetzt in {aside:?}");
            Ok(State::default())
        }
    }
}

/// Kopie behalten, wenn etwas daraus nicht uebernommen werden konnte.
pub async fn keep_copy(file: &Path) {
    let _ = fs::copy(file, beside(file, ".alt")).await;
}

/// Ersetzt die Datei in einem Schritt, damit ein Absturz sie nicht halb zuruecklaesst.
pub async fn write(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let temp = beside(file, ".tmp");
    fs::write(&temp, bytes).await?;
    fs::rename(&temp, file).await
}
