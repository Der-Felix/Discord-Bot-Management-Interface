//! HTTP-API und eingebettete Oberflaeche. Nur fuer localhost gedacht.

mod profile;
mod settings;
mod sounds;
mod sources;

use std::sync::Arc;

use axum::{
    extract::{rejection::JsonRejection, DefaultBodyLimit, Path, Request, State},
    http::{header, HeaderMap, HeaderValue, Method, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
    Json, Router,
};
use serde_json::json;

use crate::manager::{BotView, CreateBot, Manager, ManagerError, SetAiKey, SetToken, UpdateBot};

pub const PORT: u16 = 9090;
const HOSTS: [&str; 2] = ["127.0.0.1:9090", "localhost:9090"];
const ORIGINS: [&str; 2] = ["http://127.0.0.1:9090", "http://localhost:9090"];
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

pub fn router(manager: Arc<Manager>) -> Router {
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
        .layer(middleware::from_fn_with_state(manager.clone(), persist))
        .layer(middleware::from_fn(guard))
        .with_state(manager)
}

async fn asset(content_type: &'static str, body: &'static [u8]) -> impl IntoResponse {
    ([(header::CONTENT_TYPE, content_type)], body)
}

async fn list(State(m): State<Arc<Manager>>) -> Json<Vec<BotView>> {
    Json(m.list())
}

async fn create(
    State(m): State<Arc<Manager>>,
    body: Result<Json<CreateBot>, JsonRejection>,
) -> ApiResult<(StatusCode, Json<BotView>)> {
    Ok((StatusCode::CREATED, Json(m.create(parse(body)?)?)))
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

async fn remove(State(m): State<Arc<Manager>>, Path(id): Path<String>) -> ApiResult<StatusCode> {
    detached(async move { m.delete(&id).await }).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Ohne Login sind das die einzigen Schranken gegen DNS-Rebinding und CSRF.
fn check(method: &Method, headers: &HeaderMap, uri_authority: Option<&str>) -> ApiResult<()> {
    let forbidden = |m| Err(ApiError::new(StatusCode::FORBIDDEN, m));
    let allowed = |list: &[&str], v: &str| list.iter().any(|a| a.eq_ignore_ascii_case(v));

    let mut hosts = headers.get_all(header::HOST).iter();
    let host_ok = match (hosts.next(), hosts.next()) {
        (Some(h), None) => h.to_str().is_ok_and(|h| allowed(&HOSTS, h)),
        _ => false,
    };
    if !host_ok || uri_authority.is_some_and(|a| !allowed(&HOSTS, a)) {
        return forbidden("Ungültiger Host.");
    }
    if matches!(*method, Method::GET | Method::HEAD) {
        return Ok(());
    }
    let origin_ok = headers
        .get_all(header::ORIGIN)
        .iter()
        .all(|o| o.to_str().is_ok_and(|o| allowed(&ORIGINS, o)));
    let site_ok = headers
        .get_all("sec-fetch-site")
        .iter()
        .all(|s| s == "same-origin" || s == "none");
    if !origin_ok || !site_ok {
        return forbidden("Anfragen von anderen Seiten sind nicht erlaubt.");
    }
    Ok(())
}

/// Antwortet auf eine Änderung erst, wenn sie auf der Platte liegt.
async fn persist(State(m): State<Arc<Manager>>, req: Request, next: Next) -> Response {
    let reads = matches!(*req.method(), Method::GET | Method::HEAD);
    let res = next.run(req).await;
    if reads || !res.status().is_success() || m.save().await {
        return res;
    }
    ApiError::new(
        StatusCode::INTERNAL_SERVER_ERROR,
        "Die Änderung gilt, ließ sich aber nicht speichern. Prüfe den freien Speicherplatz.",
    )
    .into_response()
}

async fn guard(req: Request, next: Next) -> Response {
    let authority = req.uri().authority().map(|a| a.as_str());
    let mut res = match check(req.method(), req.headers(), authority) {
        Ok(()) => next.run(req).await,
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
    res
}
