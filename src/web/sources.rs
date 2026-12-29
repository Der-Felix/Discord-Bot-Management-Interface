//! Musikquellen: eigene Ordner und Cookies für Seiten mit Anmeldung. Beides gilt für alle Bots.

use super::{parse, ApiError, ApiResult, Json, JsonRejection, StatusCode};
use crate::discord::{cookies, parse_source};
use serde_json::{json, Value};
use std::{
    io::ErrorKind,
    path::{Path, PathBuf},
};
use tokio::fs;

/// In JSON brauchen Tabulatoren und Umbrüche doppelt so viel Platz.
pub(super) const MAX: usize = 2 * cookies::MAX;

fn root() -> PathBuf {
    std::env::var_os("DISCORD_BMI_MUSIC_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("music"))
}
fn path() -> PathBuf {
    root().join("sources.json")
}

fn invalid(message: &str) -> ApiError {
    ApiError::new(StatusCode::BAD_REQUEST, message)
}
fn io_error() -> ApiError {
    ApiError::new(
        StatusCode::INTERNAL_SERVER_ERROR,
        "Die Musikquellen konnten nicht gelesen oder gespeichert werden. Prüfe den Musikordner.",
    )
}
fn normalize(values: Vec<String>) -> ApiResult<Vec<String>> {
    if values.len() > 32 {
        return Err(invalid("Maximal 32 Musikordner sind möglich."));
    }
    let mut result = Vec::new();
    for (index, value) in values.iter().enumerate() {
        let raw = value.trim();
        let err = || {
            invalid(&format!("Zeile {} braucht eine öffentliche HTTPS-Ordneradresse ohne Zugangsdaten, Parameter oder Anker.",index+1))
        };
        let url = parse_source(raw).ok_or_else(err)?;
        let domain = url.domain().ok_or_else(err)?.trim_end_matches('.');
        if url.scheme() != "https"
            || !domain.contains('.')
            || domain.ends_with(".local")
            || domain.ends_with(".localhost")
            || raw.len() > 1000
            || raw.contains(['\\', '\r', '\n', '\t'])
            || raw.split('/').any(|p| matches!(p, "." | ".."))
            || raw.contains('%')
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || url.port().is_some()
            || url.path().contains('%')
            || url.path().contains("//")
        {
            return Err(err());
        }
        let normalized = url.to_string();
        if !result.contains(&normalized) {
            result.push(normalized);
        }
    }
    Ok(result)
}
async fn read(file: &Path) -> ApiResult<Vec<String>> {
    match fs::symlink_metadata(file).await {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(vec![]),
        Ok(m) if m.is_file() && m.len() <= 65536 => {}
        _ => return Err(io_error()),
    }
    let bytes = fs::read(file).await.map_err(|_| io_error())?;
    normalize(
        serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes))
            .map_err(|_| io_error())?,
    )
}
async fn write(file: &Path, values: Vec<String>) -> ApiResult<Vec<String>> {
    let values = normalize(values)?;
    let dir = file.parent().ok_or_else(io_error)?;
    fs::create_dir_all(dir).await.map_err(|_| io_error())?;
    let temp = dir.join(format!(".sources-{}.tmp", uuid::Uuid::new_v4()));
    let bytes = serde_json::to_vec_pretty(&values).map_err(|_| io_error())?;
    if fs::write(&temp, &bytes).await.is_err() || fs::rename(&temp, file).await.is_err() {
        let _ = fs::remove_file(temp).await;
        return Err(io_error());
    }
    Ok(values)
}

pub(super) async fn list() -> ApiResult<Json<Vec<String>>> {
    read(&path()).await.map(Json)
}
pub(super) async fn save(
    body: Result<Json<Vec<String>>, JsonRejection>,
) -> ApiResult<Json<Vec<String>>> {
    write(&path(), parse(body)?).await.map(Json)
}

/// Nur, seit wann es Cookies gibt. Ihr Inhalt verlässt den Server nie wieder.
pub(super) async fn cookies() -> Json<Value> {
    Json(json!({ "saved": cookies::saved(&root()) }))
}

async fn on_disk(
    work: impl FnOnce(PathBuf) -> Result<(), String> + Send + 'static,
) -> ApiResult<Json<Value>> {
    let done = tokio::task::spawn_blocking(|| work(root())).await;
    let done = done.map_err(|_| io_error())?;
    done.map_err(|text| invalid(&text))?;
    Ok(cookies().await)
}

pub(super) async fn save_cookies(
    body: Result<Json<String>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    let raw = parse(body)?;
    on_disk(move |root| cookies::save(&root, &raw)).await
}

pub(super) async fn remove_cookies() -> ApiResult<Json<Value>> {
    on_disk(|root| cookies::remove(&root)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_non_library_urls() {
        for value in [
            "https://open.spotify.com/track/test",
            "https://youtu.be/abcd",
            "https://spotifycdn.com/audio/",
            "https://www.youtube.com/",
            "http://example.org/",
            "https://127.0.0.1/",
            "https://a.example.org/../",
            "https://a.example.org/x?secret=1",
            "https://secret@a.example.org/",
        ] {
            assert!(normalize(vec![value.into()]).is_err());
        }
    }
    #[tokio::test]
    async fn save_reload_and_clear() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let file = root.join("sources.json");
        assert!(read(&file).await.ok().unwrap().is_empty());
        assert!(write(
            &file,
            vec![
                "https://Example.org/audio".into(),
                "https://example.org/audio/".into()
            ]
        )
        .await
        .is_ok());
        assert!(write(&file, vec!["bad".into()]).await.is_err());
        assert_eq!(
            read(&file).await.ok().unwrap(),
            ["https://example.org/audio/"]
        );
        assert!(write(&file, vec![]).await.is_ok());
        assert!(read(&file).await.ok().unwrap().is_empty());
        fs::remove_dir_all(root).await.unwrap();
    }
}
