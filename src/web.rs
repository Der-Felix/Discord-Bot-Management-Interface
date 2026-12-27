//! HTTP-API und eingebettete Oberflaeche. Lauscht nur auf localhost.

mod login;
mod profile;
mod settings;
mod sounds;
mod sources;
mod uptime;
mod users;

use std::sync::Arc;

use axum::{
    extract::{rejection::JsonRejection, DefaultBodyLimit, MatchedPath, Path, Request, State},
    http::{header, HeaderValue, Method, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
    Extension, Json, Router,
};
use serde::Serialize;
use serde_json::json;

pub use login::{domain, Access};
pub use uptime::status_page;

use crate::{
    auth::{Level, Who},
    manager::{BotView, CreateBot, Manager, ManagerError, SetAiKey, SetToken, UpdateBot},
    uptime::Monitor,
};

pub const PORT: u16 = 9090;
/// Hier liegt die oeffentliche Statusseite.
pub const STATUS_PORT: u16 = 9091;
const CSP: &str = "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: https://cdn.discordapp.com; \
                   object-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'";

pub struct ApiError(StatusCode, String);

impl ApiError {
    fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self(status, message.into())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": self.1 }))).into_response()
    }
}

impl From<ManagerError> for ApiError {
    fn from(e: ManagerError) -> Self {
        match e {
            ManagerError::Invalid(m) => Self(StatusCode::BAD_REQUEST, m),
            ManagerError::Conflict(m) => Self(StatusCode::CONFLICT, m),
            ManagerError::NotFound => Self::new(StatusCode::NOT_FOUND, "Bot nicht gefunden."),
        }
    }
}

type ApiResult<T> = Result<T, ApiError>;

pub fn router(manager: Arc<Manager>, access: Arc<Access>, monitor: Arc<Monitor>) -> Router {
    let shared = manager.clone();
    Router::new()
        .route(
            "/",
            get(|| {
                asset(
                    "text/html; charset=utf-8",
                    include_bytes!("../web/index.html"),
                )
            }),
        )
        .route(
            "/app.css",
            get(|| asset("text/css; charset=utf-8", include_bytes!("../web/app.css"))),
        )
        .route(
            "/app.js",
            get(|| {
                asset(
                    "text/javascript; charset=utf-8",
                    include_bytes!("../web/app.js"),
                )
            }),
        )
        .route(
            "/theme.js",
            get(|| {
                asset(
                    "text/javascript; charset=utf-8",
                    include_bytes!("../web/theme.js"),
                )
            }),
        )
        .merge(shared_files())
        .merge(uptime::routes())
        .route("/api/bots", get(list).post(create))
        .route("/api/music/sources", get(sources::list).put(sources::save))
        .route("/api/bots/{id}", delete(remove).put(update))
        .route("/api/bots/{id}/token", put(set_token))
        .route("/api/bots/{id}/ai-key", put(set_ai_key))
        .route("/api/bots/{id}/presence", put(profile::set_presence))
        .route(
            "/api/bots/{id}/profile",
            get(profile::show)
                .put(profile::save)
                .layer(DefaultBodyLimit::max(profile::MAX)),
        )
        .route(
            "/api/bots/{id}/servers/{server}/profile",
            get(profile::show_local)
                .put(profile::save_local)
                .layer(DefaultBodyLimit::max(profile::MAX)),
        )
        .route(
            "/api/bots/{id}/servers/{server}/settings",
            get(settings::show),
        )
        .route(
            "/api/bots/{id}/servers/{server}/settings/{module}",
            put(settings::save),
        )
        .route(
            "/api/bots/{id}/servers/{server}/feeds",
            post(settings::subscribe),
        )
        .route(
            "/api/bots/{id}/servers/{server}/feeds/{number}",
            delete(settings::unsubscribe),
        )
        .route("/api/bots/{id}/servers/{server}/sounds", get(sounds::list))
        .route(
            "/api/bots/{id}/servers/{server}/sounds/{name}",
            put(sounds::add)
                .delete(sounds::remove)
                .layer(DefaultBodyLimit::max(sounds::MAX)),
        )
        .route("/api/bots/{id}/start", post(start))
        .route("/api/bots/{id}/stop", post(stop))
        .fallback(|| async { ApiError::new(StatusCode::NOT_FOUND, "Nicht gefunden.") })
        .method_not_allowed_fallback(|| async {
            ApiError::new(StatusCode::METHOD_NOT_ALLOWED, "Methode nicht erlaubt.")
        })
        .layer(DefaultBodyLimit::max(64 * 1024))
        .layer(middleware::from_fn_with_state(
            (manager.clone(), access.clone()),
            persist,
        ))
        .layer(Extension(access.clone()))
        .layer(Extension(monitor))
        .with_state(manager)
        .merge(
            users::routes(access.clone())
                .layer(Extension(shared))
                .layer(DefaultBodyLimit::max(4 * 1024)),
        )
        .merge(login::routes(access.clone()).layer(DefaultBodyLimit::max(4 * 1024)))
        .layer(middleware::from_fn_with_state(
            access.clone(),
            login::require,
        ))
        .layer(middleware::from_fn_with_state(access, guard))
}

/// Schriften und Symbole fuer das Dashboard und die Statusseite.
fn shared_files<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new()
        .route(
            "/space-grotesk.woff2",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "font/woff2")],
                    include_bytes!("../web/space-grotesk.woff2").as_slice(),
                )
            }),
        )
        .route(
            "/inter.woff2",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "font/woff2")],
                    include_bytes!("../web/inter.woff2").as_slice(),
                )
            }),
        )
        .route(
            "/icon.svg",
            get(|| asset("image/svg+xml", include_bytes!("../web/icon.svg"))),
        )
        .route(
            "/favicon.ico",
            get(|| asset("image/x-icon", include_bytes!("../web/favicon.ico"))),
        )
        .route(
            "/touch-icon.png",
            get(|| asset("image/png", include_bytes!("../web/touch-icon.png"))),
        )
}

async fn asset(content_type: &'static str, body: &'static [u8]) -> impl IntoResponse {
    ([(header::CONTENT_TYPE, content_type)], body)
}

/// Ein Bot und was das angemeldete Konto mit ihm darf.
#[derive(Serialize)]
struct Listed {
    #[serde(flatten)]
    bot: BotView,
    level: Level,
}

async fn list(
    State(m): State<Arc<Manager>>,
    Extension(a): Extension<Arc<Access>>,
    Extension(who): Extension<Who>,
) -> ApiResult<Json<Vec<Listed>>> {
    let rights = match who.admin {
        true => Default::default(),
        false => a.auth.rights(who.id).await?,
    };
    let level = |bot: &BotView| match who.admin {
        true => Some(Level::Owner),
        false => rights.get(&bot.id).copied(),
    };
    let bots = m.list().into_iter();
    let bots = bots.filter_map(|bot| {
        Some(Listed {
            level: level(&bot)?,
            bot,
        })
    });
    Ok(Json(bots.collect()))
}

async fn create(
    State(m): State<Arc<Manager>>,
    Extension(a): Extension<Arc<Access>>,
    Extension(who): Extension<Who>,
    body: Result<Json<CreateBot>, JsonRejection>,
) -> ApiResult<(StatusCode, Json<Listed>)> {
    let req = parse(body)?;
    settings::finish(async move {
        let bot = m.create(req)?;
        let name = who.name.clone();
        if let Err(e) = a.auth.claim(who, bot.id.clone()).await {
            m.delete(&bot.id).await?;
            return Err(e.into());
        }
        a.auth.record(&name, &bot.name, "Bot erstellt").await;
        let level = Level::Owner;
        Ok((StatusCode::CREATED, Json(Listed { bot, level })))
    })
    .await
}

async fn update(
    State(m): State<Arc<Manager>>,
    Path(id): Path<String>,
    body: Result<Json<UpdateBot>, JsonRejection>,
) -> ApiResult<Json<BotView>> {
    let req = parse(body)?;
    detached(async move { m.update(&id, req).await })
        .await
        .map(Json)
}

async fn set_token(
    State(m): State<Arc<Manager>>,
    Path(id): Path<String>,
    body: Result<Json<SetToken>, JsonRejection>,
) -> ApiResult<Json<BotView>> {
    let req = parse(body)?;
    detached(async move { m.set_token(&id, req).await })
        .await
        .map(Json)
}

async fn set_ai_key(
    State(m): State<Arc<Manager>>,
    Path(id): Path<String>,
    body: Result<Json<SetAiKey>, JsonRejection>,
) -> ApiResult<Json<BotView>> {
    Ok(Json(m.set_ai_key(&id, parse(body)?)?))
}

/// Die Originalmeldung kann Eingabewerte (Token!) zitieren, daher nur der Status.
fn parse<T>(body: Result<Json<T>, JsonRejection>) -> ApiResult<T> {
    body.map(|Json(req)| req).map_err(|e| {
        ApiError::new(
            e.status(),
            match e.status() {
                StatusCode::UNSUPPORTED_MEDIA_TYPE => "Content-Type muss application/json sein.",
                StatusCode::PAYLOAD_TOO_LARGE => "Die Anfrage ist zu groß.",
                _ => "Ungültige JSON-Daten.",
            },
        )
    })
}

/// Fuehrt die Aktion zu Ende, auch wenn der Browser die Anfrage abbricht.
async fn detached<T: Send + 'static>(
    action: impl std::future::Future<Output = Result<T, ManagerError>> + Send + 'static,
) -> ApiResult<T> {
    match tokio::spawn(action).await {
        Ok(result) => Ok(result?),
        Err(_) => Err(ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Interner Fehler.",
        )),
    }
}

async fn start(State(m): State<Arc<Manager>>, Path(id): Path<String>) -> ApiResult<Json<BotView>> {
    detached(async move { m.start(&id).await }).await.map(Json)
}

async fn stop(State(m): State<Arc<Manager>>, Path(id): Path<String>) -> ApiResult<Json<BotView>> {
    detached(async move { m.stop(&id).await }).await.map(Json)
}

async fn remove(
    State(m): State<Arc<Manager>>,
    Extension(a): Extension<Arc<Access>>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    settings::finish(async move {
        m.delete(&id).await?;
        // Scheitert das, raeumt der naechste Programmstart auf.
        let _ = a.auth.forget_bot(id).await;
        Ok(StatusCode::NO_CONTENT)
    })
    .await
}

/// Was im Verlauf steht. `create` traegt sich selbst ein, dort fehlt vorher der Name.
fn action(method: &Method, route: &str) -> Option<&'static str> {
    let end = route.strip_prefix("/api/bots/{id}");
    let end = end.map(|e| e.strip_prefix("/servers/{server}").unwrap_or(e));
    let removed = method == Method::DELETE;
    Some(match (route, end) {
        ("/api/bots", _) => return None,
        ("/api/music/sources", _) => "Musikquellen geändert",
        (_, Some("")) if removed => "Bot gelöscht",
        (_, Some("")) => "Name, Module oder Regeln geändert",
        (_, Some("/token")) => "Token geändert",
        (_, Some("/ai-key")) => "API-Schlüssel geändert",
        (_, Some("/presence")) => "Status geändert",
        (_, Some("/profile")) => "Profil geändert",
        (_, Some("/settings/{module}")) => "Einstellungen geändert",
        (_, Some("/feeds")) => "Abo angelegt",
        (_, Some("/feeds/{number}")) => "Abo entfernt",
        (_, Some("/sounds/{name}")) if removed => "Sound gelöscht",
        (_, Some("/sounds/{name}")) => "Sound hochgeladen",
        (_, Some("/uptime/public")) => "Statusseite geändert",
        (_, Some("/uptime/webhook")) => "Warnung geändert",
        (_, Some("/uptime/incidents")) => "Störung oder Wartung gemeldet",
        (_, Some("/uptime/incidents/{incident}/end")) => "Meldung beendet",
        (_, Some("/uptime/incidents/{incident}")) => "Meldung gelöscht",
        (_, Some("/start")) => "Bot gestartet",
        (_, Some("/stop")) => "Bot gestoppt",
        _ => "Etwas anderes geändert",
    })
}

/// Antwortet auf eine Änderung erst, wenn sie auf der Platte liegt, und hält sie fest.
async fn persist(
    State((m, a)): State<(Arc<Manager>, Arc<Access>)>,
    req: Request,
    next: Next,
) -> Response {
    if matches!(*req.method(), Method::GET | Method::HEAD) {
        return next.run(req).await;
    }
    let who = req.extensions().get::<Who>().cloned();
    let route = req.extensions().get::<MatchedPath>();
    let what = route.and_then(|route| action(req.method(), route.as_str()));
    // Vorher, denn nach dem Löschen ist der Name weg.
    let bot = req.uri().path().strip_prefix("/api/bots/");
    let bot = bot.and_then(|end| m.get(end.split('/').next()?).ok());
    let bot = bot.map_or_else(String::new, |bot| bot.config().name.clone());
    let res = next.run(req).await;
    if !res.status().is_success() {
        return res;
    }
    if let (Some(who), Some(what)) = (who, what) {
        a.auth.record(&who.name, &bot, what).await;
    }
    if m.save().await {
        return res;
    }
    ApiError::new(
        StatusCode::INTERNAL_SERVER_ERROR,
        "Die Änderung gilt, ließ sich aber nicht speichern. Prüfe den freien Speicherplatz.",
    )
    .into_response()
}

async fn guard(State(a): State<Arc<Access>>, req: Request, next: Next) -> Response {
    let authority = req.uri().authority().map(|a| a.as_str());
    let checked = a.check(req.method(), req.headers(), authority);
    let outside = matches!(checked, Ok(true));
    let mut res = match checked {
        Ok(_) => next.run(req).await,
        Err(e) => e.into_response(),
    };
    let h = res.headers_mut();
    for (name, value) in [
        (header::CONTENT_SECURITY_POLICY, CSP),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::X_FRAME_OPTIONS, "DENY"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::CACHE_CONTROL, "no-store"),
    ] {
        h.insert(name, HeaderValue::from_static(value));
    }
    if outside {
        // Der Browser nutzt diese Domain danach ein Jahr lang nur noch mit HTTPS.
        let value = HeaderValue::from_static("max-age=31536000");
        h.insert(header::STRICT_TRANSPORT_SECURITY, value);
    }
    res
}
