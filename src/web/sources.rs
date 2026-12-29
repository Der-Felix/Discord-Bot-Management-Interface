//! Globale Musikordner und getrennte Anmeldungen für Installation, Bot und Server.

use super::{parse, ApiError, ApiResult, Json, JsonRejection, StatusCode};
use crate::discord::{cookies, parse_source};
use serde_json::{json, Value};
use std::{
    io::ErrorKind,
    path::{Path, PathBuf},
};
use tokio::fs;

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

use super::{upload, Bots, Who};
use axum::{
    extract::{DefaultBodyLimit, Path as Params, State},
    routing::get,
    Extension, Router,
};
use std::collections::HashMap;
use uuid::Uuid;

pub(super) fn cookie_routes() -> Router<Bots> {
    let methods = get(status)
        .post(challenge)
        .put(store)
        .delete(erase)
        .layer(DefaultBodyLimit::max(upload::MAX_BODY));
    Router::new()
        .route("/api/music/cookies", methods.clone())
        .route("/api/bots/{id}/music/cookies", methods.clone())
        .route("/api/bots/{id}/servers/{server}/music/cookies", methods)
}

type Keys = Params<HashMap<String, String>>;
// Die Login-Middleware prüft bei jedem Zugriff Admin- bzw. Besitzerrechte.
// UUID und Servernummer niemals als freie Pfadteile verwenden.
struct Target {
    bot: Option<Uuid>,
    server: Option<u64>,
}

impl Target {
    async fn checked(bots: &Bots, keys: Keys) -> ApiResult<Self> {
        let missing = || ApiError::new(StatusCode::NOT_FOUND, "Bot oder Server nicht gefunden.");
        let Some(id) = keys.get("id") else {
            return Ok(Self {
                bot: None,
                server: None,
            });
        };
        let bot = Uuid::parse_str(id).map_err(|_| missing())?;
        if bot.to_string() != *id {
            return Err(missing());
        }
        let server = if let Some(server) = keys.get("server") {
            let view = bots
                .list()
                .await
                .into_iter()
                .find(|b| b.id == *id)
                .ok_or_else(missing)?;
            if !view.servers.iter().any(|s| s.id == *server) {
                return Err(missing());
            }
            Some(server.parse().map_err(|_| missing())?)
        } else {
            bots.name(id).await?;
            None
        };
        Ok(Self {
            bot: Some(bot),
            server,
        })
    }

    fn context(&self, who: &Who) -> String {
        format!("music/{}/{:?}/{:?}", who.session, self.bot, self.server)
    }

    fn folder(&self) -> PathBuf {
        match self.bot {
            Some(id) => cookies::scoped(&root(), id, self.server),
            None => root(),
        }
    }

    fn status(&self) -> Json<Value> {
        let saved = cookies::saved(&self.folder());
        let Some(id) = self.bot else {
            return Json(json!({"saved":saved}));
        };
        let source = if saved.is_some() {
            if self.server.is_some() {
                "server"
            } else {
                "bot"
            }
        } else if self.server.is_some()
            && cookies::saved(&cookies::scoped(&root(), id, None)).is_some()
        {
            "bot"
        } else if cookies::saved(&root()).is_some() {
            "global"
        } else {
            "none"
        };
        Json(json!({"saved":saved,"source":source}))
    }
}

async fn status(State(bots): State<Bots>, keys: Keys) -> ApiResult<Json<Value>> {
    Ok(Target::checked(&bots, keys).await?.status())
}

async fn challenge(
    State(bots): State<Bots>,
    Extension(who): Extension<Who>,
    keys: Keys,
) -> ApiResult<Json<Value>> {
    let target = Target::checked(&bots, keys).await?;
    upload::issue(&target.context(&who))
        .map(Json)
        .map_err(|msg| ApiError::new(StatusCode::SERVICE_UNAVAILABLE, msg))
}

// Das Entfernen eines Bots und der letzte Schreibzugriff dürfen sich nicht überholen.
static WRITES: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn update(bots: Bots, keys: Keys, body: Option<(Who, Value)>) -> ApiResult<Json<Value>> {
    let guard = WRITES.lock().await;
    let target = Target::checked(&bots, keys).await?;
    let result = tokio::task::spawn_blocking(move || {
        let _guard = guard;
        let folder = target.folder();
        if let Some((who, envelope)) = body {
            let text = upload::open(&target.context(&who), envelope)?;
            cookies::save(&folder, &text)?;
        } else {
            cookies::remove(&folder)?;
        }
        Ok::<_, String>(target.status())
    })
    .await
    .map_err(|_| io_error())?;
    result.map_err(|msg| invalid(&msg))
}

async fn store(
    State(bots): State<Bots>,
    Extension(who): Extension<Who>,
    keys: Keys,
    body: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    update(bots, keys, Some((who, parse(body)?))).await
}

async fn erase(State(bots): State<Bots>, keys: Keys) -> ApiResult<Json<Value>> {
    update(bots, keys, None).await
}

pub(super) async fn forget_bot(id: &str) {
    let Ok(id) = Uuid::parse_str(id) else { return };
    let guard = WRITES.lock().await;
    if !matches!(
        tokio::task::spawn_blocking(move || {
            let _guard = guard;
            cookies::remove_bot(&root(), id)
        })
        .await,
        Ok(Ok(()))
    ) {
        tracing::warn!("Cookies des gelöschten Bots konnten nicht entfernt werden");
    }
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
