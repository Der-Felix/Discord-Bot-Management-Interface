//! HTTP-API und eingebettete Oberflaeche. Lauscht nur auf localhost.

pub(crate) mod actions;
mod center;
mod configs;
mod door;
mod feeds;
mod front;
mod guests;
mod journal;
mod legal;
mod limit;
mod login;
mod logins;
mod metrics;
mod monitoring;
mod own;
mod pages;
mod profile;
mod queue;
mod safety;
mod settings;
mod sounds;
mod sources;
mod upload;
mod uptime;
mod users;

use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    sync::Arc,
    time::Duration,
};

use axum::{
    body::{to_bytes, Body, Bytes},
    extract::{rejection::JsonRejection, DefaultBodyLimit, MatchedPath, Path, Request, State},
    http::{header, HeaderMap, HeaderValue, Method, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
    Extension, Json, Router,
};
use futures::{stream, StreamExt};
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use tokio::{sync::Semaphore, time::Instant};

pub use limit::Limits;
pub use login::{domain, Access};
pub use logins::watch as watch_logins;
pub use pages::error_page;
pub use uptime::status_page;

use crate::{
    auth::{Guest, Level, Who},
    discord::DiscordConnector,
    fleet::{self, Bots, Fleet, Seen},
    manager::{BotView, CreateBot, Manager, ManagerError, SetAiKey, SetToken, UpdateBot},
    uptime::Monitor,
};

pub const PORT: u16 = 9090;
/// Hier liegt die oeffentliche Statusseite.
pub const STATUS_PORT: u16 = 9091;
/// `frame-src`: Eingebettetes auf eigenen Dashboards und der Blick auf die Statusseite. Fremde
/// Seiten laufen dort abgeschottet und kommen nicht an das Dashboard.
const CSP: &str = "default-src 'self'; img-src 'self' data: https://cdn.discordapp.com; \
                   frame-src https: http://127.0.0.1:9091 http://localhost:9091; \
                   object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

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
            ManagerError::Unavailable(m) => Self(StatusCode::SERVICE_UNAVAILABLE, m),
            ManagerError::NotFound => Self::new(StatusCode::NOT_FOUND, "Bot nicht gefunden."),
        }
    }
}

type ApiResult<T> = Result<T, ApiError>;

pub fn router(bots: impl Into<Bots>, access: Arc<Access>, monitor: Arc<Monitor>) -> Router {
    let bots = bots.into();
    let own = match &bots {
        Bots::One(manager) => bot_routes()
            .layer(middleware::from_fn_with_state(
                manager.clone(),
                guests::check_rank,
            ))
            .with_state(manager.clone()),
        // Dieselben Wege, aber jede Anfrage beantwortet der Arbeiter des Bots.
        Bots::Many(fleet) => bot_routes()
            .layer(middleware::from_fn_with_state(fleet.clone(), pass_on))
            .with_state(Manager::new(Arc::new(DiscordConnector::default()))),
    };
    dashboard_files()
        // Damit laesst sich das Dashboard als App installieren. Absichtlich ohne Service Worker:
        // So bleibt nichts auf dem Geraet liegen, und nach einem Update ist alles sofort neu.
        .route(
            "/app.webmanifest",
            get(|| {
                asset(
                    "application/manifest+json",
                    include_bytes!("../web/app.webmanifest"),
                )
            }),
        )
        .route(
            "/app-192.png",
            get(|| asset("image/png", include_bytes!("../web/app-192.png"))),
        )
        .route(
            "/app-512.png",
            get(|| asset("image/png", include_bytes!("../web/app-512.png"))),
        )
        .route(
            "/app-mask.png",
            get(|| asset("image/png", include_bytes!("../web/app-mask.png"))),
        )
        .merge(shared_files())
        .merge(legal::pages(access.clone()))
        .merge(uptime::routes())
        .merge(queue::routes())
        .merge(metrics::routes())
        .merge(feeds::routes())
        .route("/api/bots", get(list).post(create))
        .route("/api/music/sources", get(sources::list).put(sources::save))
        .merge(sources::cookie_routes())
        .merge(logins::routes())
        .route("/api/log", get(journal::program))
        .route("/api/trouble", get(journal::trouble))
        .route("/api/activity", get(journal::activity))
        .route("/api/bots/{id}", delete(remove))
        .merge(own)
        .fallback(|| async { ApiError::new(StatusCode::NOT_FOUND, "Nicht gefunden.") })
        .method_not_allowed_fallback(|| async {
            ApiError::new(StatusCode::METHOD_NOT_ALLOWED, "Methode nicht erlaubt.")
        })
        .layer(DefaultBodyLimit::max(64 * 1024))
        .layer(middleware::from_fn_with_state(
            (bots.clone(), access.clone()),
            persist,
        ))
        .layer(Extension(access.clone()))
        .layer(Extension(monitor.clone()))
        .with_state(bots.clone())
        .merge(front::routes(access.clone(), monitor.clone()).layer(DefaultBodyLimit::max(1024)))
        .merge(
            monitoring::routes(access.clone())
                .layer(Extension(monitor.clone()))
                .layer(DefaultBodyLimit::max(4 * 1024)),
        )
        .merge(
            safety::routes(access.clone())
                .layer(Extension(bots.clone()))
                .layer(DefaultBodyLimit::max(1024)),
        )
        .merge(
            center::routes(access.clone())
                .layer(Extension(bots.clone()))
                .layer(DefaultBodyLimit::max(1024)),
        )
        .merge(
            configs::routes(access.clone())
                .layer(Extension(bots.clone()))
                .layer(DefaultBodyLimit::max(64 * 1024)),
        )
        .merge(
            users::routes(access.clone())
                .layer(Extension(bots.clone()))
                .layer(DefaultBodyLimit::max(64 * 1024)),
        )
        .merge(
            legal::routes(access.clone())
                .layer(Extension(bots.clone()))
                .layer(Extension(monitor))
                // Zwei lange Texte, Umlaute zaehlen doppelt.
                .layer(DefaultBodyLimit::max(256 * 1024)),
        )
        .merge(
            guests::routes(access.clone())
                .layer(Extension(bots))
                .layer(DefaultBodyLimit::max(4 * 1024)),
        )
        .merge(door::routes(access.clone()).layer(DefaultBodyLimit::max(3 * crate::tls::MAX)))
        .merge(login::routes(access.clone()).layer(DefaultBodyLimit::max(4 * 1024)))
        .merge(own::routes(access.clone()).layer(DefaultBodyLimit::max(8 * 1024)))
        .layer(middleware::from_fn_with_state(
            access.clone(),
            login::require,
        ))
        .layer(middleware::from_fn_with_state(access, guard))
        .layer(middleware::from_fn(pages::dress))
}

/// Alles, was nur den Prozess mit dem Bot betrifft.
fn bot_routes() -> Router<Arc<Manager>> {
    Router::new()
        .route("/api/bots/{id}", put(update))
        .route("/api/bots/{id}/configs", get(configs::list))
        .route("/api/bots/{id}/token", put(set_token))
        .route("/api/bots/{id}/ai-key", put(set_ai_key))
        .route("/api/bots/{id}/presence", put(profile::set_presence))
        .route(
            "/api/bots/{id}/profile",
            get(profile::show)
                .put(profile::save)
                .layer(DefaultBodyLimit::max(profile::MAX))
                .layer(middleware::from_fn(few_at_once)),
        )
        .route(
            "/api/bots/{id}/servers/{server}/profile",
            get(profile::show_local)
                .put(profile::save_local)
                .layer(DefaultBodyLimit::max(profile::MAX))
                .layer(middleware::from_fn(few_at_once)),
        )
        .route(
            "/api/bots/{id}/servers/{server}/settings",
            get(settings::show),
        )
        .route(
            "/api/bots/{id}/servers/{server}/settings/{module}",
            put(settings::save).layer(DefaultBodyLimit::max(settings::MAX)),
        )
        .route(
            "/api/bots/{id}/servers/{server}/filters",
            get(settings::filters),
        )
        .route(
            "/api/bots/{id}/servers/{server}/feeds",
            post(settings::subscribe),
        )
        .route(
            "/api/bots/{id}/servers/{server}/feeds/{number}",
            delete(settings::unsubscribe),
        )
        .route(
            "/api/bots/{id}/servers/{server}/music",
            get(settings::music).post(settings::steer),
        )
        .route(
            "/api/bots/{id}/servers/{server}/actions",
            get(actions::list),
        )
        .route(
            "/api/bots/{id}/servers/{server}/actions/{key}",
            post(actions::run),
        )
        .route(
            "/api/bots/{id}/servers/{server}/members/{user}",
            get(settings::member).delete(settings::forget_member),
        )
        .route("/api/bots/{id}/servers/{server}/sounds", get(sounds::list))
        .route(
            "/api/bots/{id}/servers/{server}/sounds/{name}",
            put(sounds::add)
                .delete(sounds::remove)
                .layer(DefaultBodyLimit::max(sounds::MAX))
                .layer(middleware::from_fn(few_at_once)),
        )
        .route(
            "/api/bots/{id}/log",
            get(journal::show)
                .put(journal::detail)
                .delete(journal::clear),
        )
        .route("/api/bots/{id}/check", post(journal::check))
        .route("/api/bots/{id}/start", post(start))
        .route("/api/bots/{id}/stop", post(stop))
}

/// Grosse Dateien liegen ganz im Speicher und starten FFmpeg. Mehr als zwei auf einmal warten,
/// bevor ihr Inhalt gelesen wird.
async fn few_at_once(req: Request, next: Next) -> Response {
    if req.method() != Method::PUT {
        return next.run(req).await;
    }
    match large().await {
        Ok(_place) => next.run(req).await,
        Err(e) => e.into_response(),
    }
}

async fn large() -> ApiResult<tokio::sync::SemaphorePermit<'static>> {
    static PLACES: Semaphore = Semaphore::const_new(2);
    let place = tokio::time::timeout(Duration::from_secs(30), PLACES.acquire()).await;
    let text = "Gerade werden schon andere Dateien verarbeitet. Versuche es gleich noch einmal.";
    let busy = || ApiError::new(StatusCode::TOO_MANY_REQUESTS, text);
    place.ok().and_then(Result::ok).ok_or_else(busy)
}

const LONG: &str = "Das ist zu viel Text auf einmal.";

async fn pass_on(State(fleet): State<Arc<Fleet>>, req: Request, _: Next) -> ApiResult<Response> {
    let (parts, body) = req.into_parts();
    let path = parts.uri.path();
    let id = path.split('/').nth(3).unwrap_or_default();
    let is_file = path.contains("/sounds/") || path.ends_with("/profile");
    // Die genauen Grenzen einzelner Wege prueft der Arbeiter.
    let (most, text) = match parts.method {
        Method::PUT if is_file => (sounds::MAX, "Die Datei darf höchstens 25 MiB groß sein."),
        Method::PUT if path.contains("/settings/") => (settings::MAX, LONG),
        Method::GET | Method::HEAD => (0, "Diese Anfrage darf keinen Inhalt haben."),
        _ => (64 * 1024, LONG),
    };
    let _place = match most {
        sounds::MAX => Some(large().await?),
        _ => None,
    };
    let body = to_bytes(body, most).await;
    let body = body.map_err(|_| ApiError::new(StatusCode::PAYLOAD_TOO_LARGE, text))?;
    let kind = parts.headers.get(header::CONTENT_TYPE).cloned();
    let guest = parts.extensions.get().map(|guests::Acting(user)| *user);
    let acting = fleet::Acting {
        guest,
        name: actions::Named::of(&parts.extensions),
    };
    let answer = fleet.pass_on(id, parts.method, path, kind, acting, body);
    let answer = answer.await?;
    let mut res = (answer.status, answer.body).into_response();
    match answer.kind {
        Some(kind) => res.headers_mut().insert(header::CONTENT_TYPE, kind),
        None => res.headers_mut().remove(header::CONTENT_TYPE),
    };
    Ok(res)
}

/// Schnittstelle eines Arbeiters, nur fuer den Hauptprozess.
pub(crate) fn worker(manager: Arc<Manager>, secret: String) -> Router {
    let secret: [u8; 32] = Sha256::digest(secret).into();
    let state = |State(m): State<Arc<Manager>>| async move {
        let seen = m.watch().into_iter().map(|w| (w.id, (w.wanted, w.facts)));
        let mut seen: HashMap<_, _> = seen.collect();
        let seen = |view: BotView| {
            let (wanted, facts) = seen.remove(&view.id).unwrap_or_default();
            Seen {
                view,
                wanted,
                facts,
            }
        };
        Json(m.list().into_iter().map(seen).collect::<Vec<_>>())
    };
    let used = |State(m): State<Arc<Manager>>, Json(req): Json<SetToken>| async move {
        Json(m.uses(&req.token))
    };
    let new = |State(m): State<Arc<Manager>>, body| async move {
        ApiResult::Ok(Json(m.create(parse::<CreateBot>(body)?)?))
    };
    let remove = |State(m): State<Arc<Manager>>, Path(id): Path<String>| async move {
        detached(async move { m.delete(&id).await }).await?;
        ApiResult::Ok(StatusCode::NO_CONTENT)
    };
    let save = |State(m): State<Arc<Manager>>, req: Request, next: Next| async move {
        let reads = req.method() == Method::GET;
        let res = next.run(req).await;
        match reads || !res.status().is_success() || m.save().await {
            true => res,
            false => unsaved(),
        }
    };
    let check = move |mut req: Request, next: Next| async move {
        let given = req.headers().get(fleet::HEADER).map(|v| v.as_bytes());
        // Pruefsummen, damit die Dauer des Vergleichs nichts verraet.
        match given.is_some_and(|given| Sha256::digest(given)[..] == secret) {
            true => {
                if let Some(user) = req.headers().get(fleet::GUEST) {
                    // Unlesbar ist 0, und die gibt es bei Discord nicht.
                    let user = user.to_str().ok().and_then(|user| user.parse().ok());
                    let acting = guests::Acting(user.unwrap_or(0));
                    req.extensions_mut().insert(acting);
                }
                if let Some(name) = req.headers().get(fleet::NAME) {
                    if let Some(named) = actions::Named::unpack(name) {
                        req.extensions_mut().insert(named);
                    }
                }
                next.run(req).await
            }
            false => StatusCode::FORBIDDEN.into_response(),
        }
    };
    Router::new()
        .route("/alive", get(|| async {}))
        .route("/state", get(state))
        .route("/used", post(used))
        .route(
            "/notes",
            post(journal::notes_of).layer(DefaultBodyLimit::max(4 << 20)),
        )
        .route("/bots", post(new))
        .route("/api/bots/{id}", delete(remove))
        .merge(bot_routes().layer(middleware::from_fn_with_state(
            manager.clone(),
            guests::check_rank,
        )))
        .layer(middleware::from_fn_with_state(manager.clone(), save))
        // Bei einer Sammeländerung speichert der Handler selbst, wenn sich etwas ändert.
        .route("/configs/{id}", post(configs::change))
        .layer(DefaultBodyLimit::max(64 * 1024))
        .layer(middleware::from_fn(check))
        .with_state(manager)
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

// Dieselbe Liste bestimmt die eingebetteten Dateien und den Zugriff vor der Anmeldung.
macro_rules! dashboard_files {
    ($($name:literal),+ $(,)?) => {
        const DASHBOARD_FILES: &[(&str, &[u8])] = &[
            $((concat!("/", $name), include_bytes!(concat!("../web/", $name)))),+
        ];
    };
}

dashboard_files!(
    "theme.js",
    "app.css",
    "appearance.css",
    "navigate.css",
    "notices.css",
    "layouts.css",
    "metrics.css",
    "configs.css",
    "rehearsal.css",
    "states.css",
    "setup.css",
    "center.css",
    "logins.css",
    "upload.js",
    "import-help.js",
    "app.js",
    "bot.js",
    "controls.js",
    "map.js",
    "actions.js",
    "public.js",
    "board.js",
    "appearance.js",
    "navigate.js",
    "notices.js",
    "metrics.js",
    "configs.js",
    "rehearsal.js",
    "states.js",
    "setup.js",
    "center.js",
    "logins.js",
    "account.js",
);

fn dashboard_files() -> Router<Bots> {
    let mut files = Router::new();
    for &(path, bytes) in DASHBOARD_FILES {
        let mime = if path.ends_with(".css") {
            "text/css; charset=utf-8"
        } else {
            "text/javascript; charset=utf-8"
        };
        files = files.route(path, get(move || asset(mime, bytes)));
    }
    files
}

async fn asset(content_type: &'static str, body: &'static [u8]) -> impl IntoResponse {
    ([(header::CONTENT_TYPE, content_type)], body)
}

/// Ein Bot und was das angemeldete Konto mit ihm darf.
#[derive(Serialize)]
struct Listed {
    #[serde(flatten)]
    bot: BotView,
    level: Shown,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Shown {
    Account(Level),
    /// Stellt nur die eigenen Server ein.
    Guest(&'static str),
}

async fn list(
    State(m): State<Bots>,
    Extension(a): Extension<Arc<Access>>,
    who: Option<Extension<Who>>,
    guest: Option<Extension<Guest>>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let bots: Vec<_> = match (who, guest) {
        (Some(Extension(who)), _) => {
            let rights = match who.admin {
                true => Default::default(),
                false => a.auth.rights(who.id).await?,
            };
            let level = |bot: &BotView| match who.admin {
                true => Some(Level::Owner),
                false => rights.of(&bot.id),
            };
            let bots = m.list().await.into_iter();
            let bots = bots.filter_map(|bot| {
                Some(Listed {
                    level: Shown::Account(level(&bot)?),
                    bot,
                })
            });
            bots.collect()
        }
        (None, Some(Extension(guest))) => {
            let open = a.auth.open_bots().await?;
            let bots = m.list().await.into_iter();
            let bots = bots.filter(|bot| open.contains(&bot.id));
            let bots = bots.map(|bot| Listed {
                bot: guests::view(bot, &guest),
                level: Shown::Guest("guest"),
            });
            bots.filter(|own| !own.bot.servers.is_empty()).collect()
        }
        (None, None) => vec![],
    };
    let body = serde_json::to_vec(&bots).unwrap_or_default();
    // Jedes offene Dashboard fragt alle paar Sekunden. Meist hat sich nichts geaendert.
    let mut hash = DefaultHasher::new();
    body.hash(&mut hash);
    let tag = format!("\"{:016x}\"", hash.finish());
    if headers
        .get(header::IF_NONE_MATCH)
        .is_some_and(|known| known == tag.as_str())
    {
        return Ok(StatusCode::NOT_MODIFIED.into_response());
    }
    let kind = "application/json".to_owned();
    Ok(([(header::ETAG, tag), (header::CONTENT_TYPE, kind)], body).into_response())
}

async fn create(
    State(m): State<Bots>,
    Extension(a): Extension<Arc<Access>>,
    Extension(who): Extension<Who>,
    body: Result<Json<CreateBot>, JsonRejection>,
) -> ApiResult<(StatusCode, Json<Listed>)> {
    let req = parse(body)?;
    settings::finish(async move {
        let bot = m.create(req).await?;
        if let Err(e) = a.auth.claim(who.clone(), bot.id.clone()).await {
            m.delete(&bot.id).await?;
            return Err(e.into());
        }
        a.auth.log(&who, &bot.name, "Bot erstellt").await;
        let level = Shown::Account(Level::Owner);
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
    State(m): State<Bots>,
    Extension(a): Extension<Arc<Access>>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    settings::finish(async move {
        m.delete(&id).await?;
        sources::forget_bot(&id).await;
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
        // Ohne den Namen, er ist oft eine E-Mail-Adresse.
        ("/api/logins", _) => "YouTube-Anmeldung im Konto hinterlegt",
        ("/api/logins/{login}", _) if removed => "YouTube-Anmeldung aus dem Konto gelöscht",
        ("/api/logins/{login}", _) => "YouTube-Anmeldung im Konto geändert",
        // Trägt sich selbst ein, der Bot steht nicht in der Adresse.
        ("/api/logins/{login}/places", _) => return None,
        ("/api/music/cookies", _) | (_, Some("/music/cookies")) if removed => {
            "Cookies für Musik gelöscht"
        }
        ("/api/music/cookies", _) | (_, Some("/music/cookies")) => "Cookies für Musik hinterlegt",
        (_, Some("")) if removed => "Bot gelöscht",
        (_, Some("")) => "Name, Module oder Regeln geändert",
        (_, Some("/token")) => "Token geändert",
        (_, Some("/ai-key")) => "API-Schlüssel geändert",
        (_, Some("/presence")) => "Status geändert",
        (_, Some("/profile")) => "Profil geändert",
        (_, Some("/settings/{module}")) => "Einstellungen geändert",
        // Ohne die Nummer, sonst bliebe genau das übrig, was weg soll.
        (_, Some("/members/{user}")) => "Daten eines Mitglieds gelöscht",
        // Welche es war, steht im Protokoll des Bots.
        (_, Some("/actions/{key}")) => "Aktion ausgelöst",
        (_, Some("/feeds")) => "Abo angelegt",
        (_, Some("/feeds/{number}")) => "Abo entfernt",
        // Pause und Lautstärke füllten sonst den ganzen Verlauf.
        (_, Some("/music")) => return None,
        (_, Some("/queue")) => "Musik-Link angelegt",
        (_, Some("/queue/{link}")) => "Musik-Link gelöscht",
        (_, Some("/sounds/{name}")) if removed => "Sound gelöscht",
        (_, Some("/sounds/{name}")) => "Sound hochgeladen",
        (_, Some("/uptime/public")) => "Statusseite geändert",
        (_, Some("/uptime/webhook")) => "Warnung geändert",
        (_, Some("/uptime/incidents")) => "Störung oder Wartung gemeldet",
        (_, Some("/uptime/incidents/{incident}/end")) => "Meldung beendet oder abgesagt",
        (_, Some("/uptime/incidents/{incident}")) => "Meldung gelöscht",
        (_, Some("/start")) => "Bot gestartet",
        (_, Some("/stop")) => "Bot gestoppt",
        _ => "Etwas anderes geändert",
    })
}

/// Wege, bei denen `POST` nur einen Schlüssel für das Hochladen holt oder etwas prüft.
fn changes_nothing(route: &str) -> bool {
    route.ends_with("/music/cookies")
        || route.ends_with("/music/cookies/test")
        || route.starts_with("/api/logins")
}

/// Antwortet auf eine Änderung erst, wenn sie auf der Platte liegt, und hält sie fest.
async fn persist(State((m, a)): State<(Bots, Arc<Access>)>, req: Request, next: Next) -> Response {
    if matches!(*req.method(), Method::GET | Method::HEAD)
        || req.method() == Method::POST
            && req
                .extensions()
                .get::<MatchedPath>()
                .is_some_and(|p| changes_nothing(p.as_str()))
    {
        return next.run(req).await;
    }
    let who = req.extensions().get::<Who>();
    let guest = req.extensions().get::<Guest>();
    let who = who
        .map(|who| (who.name.clone(), who.source.clone()))
        .or_else(|| guest.map(|guest| (guest.label(), guest.source.clone())));
    let route = req.extensions().get::<MatchedPath>();
    let what = route.and_then(|route| action(req.method(), route.as_str()));
    // Vorher, denn nach dem Löschen ist der Name weg.
    let bot = req.uri().path().strip_prefix("/api/bots/");
    let bot = match bot.and_then(|end| end.split('/').next()) {
        Some(id) => m.name(id).await.unwrap_or_default(),
        None => String::new(),
    };
    let res = next.run(req).await;
    if !res.status().is_success() {
        return res;
    }
    if let (Some((who, source)), Some(what)) = (who, what) {
        a.auth.record(&who, &bot, what, &source).await;
    }
    match m.save().await {
        true => res,
        false => unsaved(),
    }
}

const UNSAVED: &str =
    "Die Änderung gilt, ließ sich aber nicht speichern. Prüfe den freien Speicherplatz.";

fn unsaved() -> Response {
    ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, UNSAVED).into_response()
}

/// Trennt die Seite von allen anderen und nimmt ihr, was sie nicht braucht.
fn harden(h: &mut HeaderMap) {
    for (name, value) in [
        ("cross-origin-opener-policy", "same-origin"),
        ("cross-origin-resource-policy", "same-origin"),
        ("x-permitted-cross-domain-policies", "none"),
        ("x-robots-tag", "noindex, nofollow"),
        (
            "permissions-policy",
            "accelerometer=(), camera=(), display-capture=(), geolocation=(), gyroscope=(), \
             microphone=(), midi=(), payment=(), usb=(), publickey-credentials-create=(self), \
             publickey-credentials-get=(self)",
        ),
    ] {
        h.insert(name, HeaderValue::from_static(value));
    }
}

/// So lange darf der Inhalt einer Anfrage brauchen.
const SLOWEST: Duration = Duration::from_secs(60);

/// Ob alle, die den Weg lesen, denselben sehen. `..` und `\\` machen manche daraus einen anderen,
/// auch als Prozentzeichen geschrieben.
fn is_plain(path: &str) -> bool {
    let path = path.to_ascii_lowercase().replace("%2e", ".");
    !path.contains('\\')
        && !path.contains("%5c")
        && !path.contains("%2f")
        && !path.split('/').any(|part| part == "." || part == "..")
}

/// Bricht ab, wenn der Inhalt troepfelt. Sonst hielten wenige Anfragen den Server auf.
fn in_time(req: Request) -> Request {
    let end = Instant::now() + SLOWEST;
    req.map(|body| {
        Body::from_stream(stream::unfold(
            Some(body.into_data_stream()),
            move |body| async move {
                let mut body = body?;
                match tokio::time::timeout_at(end, body.next()).await {
                    Ok(part) => Some((part?, Some(body))),
                    Err(late) => Some((Err::<Bytes, _>(axum::Error::new(late)), None)),
                }
            },
        ))
    })
}

async fn guard(State(a): State<Arc<Access>>, req: Request, next: Next) -> Response {
    let authority = req.uri().authority().map(|a| a.as_str());
    let checked = a.check(req.method(), req.headers(), authority);
    let outside = matches!(checked, Ok(true));
    let plain = match is_plain(req.uri().path()) {
        true => Ok(()),
        false => Err(ApiError::new(StatusCode::BAD_REQUEST, "Ungültige Adresse.")),
    };
    let allowed = checked.and(plain).and_then(|_| a.limit(&req));
    let mut res = match allowed {
        Ok(_) => next.run(in_time(req)).await,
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
    harden(h);
    if outside {
        // Der Browser nutzt diese Domain danach zwei Jahre lang nur noch mit HTTPS.
        let value = HeaderValue::from_static("max-age=63072000");
        h.insert(header::STRICT_TRANSPORT_SECURITY, value);
    }
    res
}
