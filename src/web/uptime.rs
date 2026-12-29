//! Verfuegbarkeit im Dashboard und die oeffentliche Statusseite.
//!
//! Die Seite laeuft auf einem eigenen Port. Dort gibt es keine Anmeldung, und jede Antwort
//! liegt schon fertig bereit. Aendern laesst sich nur eines: die Warteschlange, und auch
//! die nur mit einem gueltigen Link, siehe `queue`.

use std::sync::Arc;

use axum::{
    extract::{rejection::JsonRejection, DefaultBodyLimit, Path, Request, State},
    http::{header, HeaderValue, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
    Extension, Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};

use super::{asset, front, legal, parse, queue, Access, ApiError, ApiResult, Bots};
use crate::legal::links;
use crate::uptime::{extras::Extra, Error, Monitor, NewIncident};

/// Einbetten darf die Seite nur das eigene Dashboard, das sie so von aussen zeigt.
const CSP: &str = "default-src 'self'; object-src 'none'; base-uri 'none'; form-action 'none'; \
                   frame-ancestors ";

pub(super) type Input<T> = Result<Json<T>, JsonRejection>;
type Shared = Extension<Arc<Monitor>>;
type Log = Extension<Arc<Access>>;

impl From<Error> for ApiError {
    fn from(e: Error) -> Self {
        match e {
            Error::Invalid(m) => Self(StatusCode::BAD_REQUEST, m),
            Error::Missing => Self::new(StatusCode::NOT_FOUND, "Das gibt es nicht mehr."),
            Error::Failed => Self::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Das ist gerade nicht möglich. Näheres steht im Protokoll des Servers.",
            ),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Shown {
    shown: bool,
    /// Fehlt, wenn sich daran nichts aendert.
    extras: Option<Vec<Extra>>,
    about: Option<String>,
}

// Absichtlich kein `Debug`: Wer die Adresse kennt, kann in den Kanal schreiben.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Hook {
    url: String,
}

pub fn routes() -> Router<Bots> {
    Router::new()
        .route("/api/bots/{id}/uptime", get(details))
        .route("/api/bots/{id}/uptime/public", put(show))
        .route("/api/bots/{id}/uptime/webhook", put(set_hook))
        .route("/api/bots/{id}/uptime/incidents", post(add))
        .route("/api/bots/{id}/uptime/incidents/{incident}", delete(remove))
        .route("/api/bots/{id}/uptime/incidents/{incident}/end", post(end))
}

async fn details(
    Extension(m): Shared,
    Extension(a): Log,
    Path(bot): Path<String>,
) -> ApiResult<Json<Value>> {
    let details = m.details(&bot).await?;
    let place = front::place(&a, &m).await?;
    Ok(Json(json!({
        "details": details,
        "link": format!("{}{bot}", place.bots),
        "all": place.all,
        "local": place.local,
    })))
}

async fn show(
    Extension(m): Shared,
    Extension(a): Log,
    Path(bot): Path<String>,
    body: Input<Shown>,
) -> ApiResult<Json<Value>> {
    let new = parse(body)?;
    m.show(&bot, new.shown, new.extras, new.about.as_deref())
        .await?;
    details(Extension(m), Extension(a), Path(bot)).await
}

async fn set_hook(
    Extension(m): Shared,
    Extension(a): Log,
    Path(bot): Path<String>,
    body: Input<Hook>,
) -> ApiResult<Json<Value>> {
    m.set_hook(&bot, &parse(body)?.url).await?;
    details(Extension(m), Extension(a), Path(bot)).await
}

async fn add(
    Extension(m): Shared,
    Extension(a): Log,
    Path(bot): Path<String>,
    body: Input<NewIncident>,
) -> ApiResult<Json<Value>> {
    m.add_incident(&bot, parse(body)?).await?;
    details(Extension(m), Extension(a), Path(bot)).await
}

/// Eine Zahl, die keine ist, meint eine Meldung, die es nicht gibt.
fn number(raw: &str) -> ApiResult<i64> {
    raw.parse().map_err(|_| Error::Missing.into())
}

async fn end(
    Extension(m): Shared,
    Extension(a): Log,
    Path((bot, incident)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    m.end_incident(&bot, number(&incident)?).await?;
    details(Extension(m), Extension(a), Path(bot)).await
}

async fn remove(
    Extension(m): Shared,
    Extension(a): Log,
    Path((bot, incident)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    m.remove_incident(&bot, number(&incident)?).await?;
    details(Extension(m), Extension(a), Path(bot)).await
}

/// Die oeffentliche Seite. `/` zeigt alle freigegebenen Bots, `/{id}` nur einen.
pub fn status_page(monitor: Arc<Monitor>, access: Arc<Access>) -> Router {
    let own = access.clone();
    let page = || async move {
        let texts = own.texts().await?;
        let page = include_str!("../../web/status.html");
        ApiResult::Ok(legal::html(page.replace("<!-- links -->", &links(&texts))))
    };
    let one = page.clone();
    let one = |State(m): State<Arc<Monitor>>, Path(id): Path<String>| async move {
        match m.is_shown(&id) {
            true => one().await,
            false => {
                let text = "Dieser Bot steht nicht auf der Statusseite.";
                Err(ApiError::new(StatusCode::NOT_FOUND, text))
            }
        }
    };

    let own = access.clone();
    let music = || async move {
        let texts = own.texts().await?;
        let page = include_str!("../../web/queue.html");
        ApiResult::Ok(legal::html(page.replace("<!-- links -->", &links(&texts))))
    };
    let desk = queue::Desk::new(monitor.clone(), access.clone());
    let steer = get(queue::state)
        .post(queue::order)
        .layer(DefaultBodyLimit::max(queue::MAX_BODY))
        .with_state(desk);

    let js = include_bytes!("../../web/status.js");
    let queue_js = include_bytes!("../../web/queue.js");
    let theme = include_bytes!("../../web/theme.js");
    let script = "text/javascript; charset=utf-8";
    Router::new()
        .route("/", get(page))
        .route("/{id}", get(one))
        .merge(legal::pages(access.clone()))
        .route("/status.json", get(current))
        .route("/bild/{id}", get(picture))
        .route("/musik", get(music))
        .route("/queue.js", get(move || asset(script, queue_js)))
        .route("/queue.json", steer)
        .route("/feed/{file}", get(feed))
        .route("/status.js", get(move || asset(script, js)))
        .route("/theme.js", get(move || asset(script, theme)))
        .merge(super::shared_files())
        .fallback(|| async { ApiError::new(StatusCode::NOT_FOUND, "Nicht gefunden.") })
        .layer(DefaultBodyLimit::max(0))
        .layer(middleware::map_request(|req: Request| async {
            super::in_time(req)
        }))
        .layer(middleware::from_fn_with_state(access, harden))
        .layer(middleware::from_fn(super::pages::dress))
        .with_state(monitor)
}

fn csp(access: &Access) -> HeaderValue {
    // Die Adressen sind schon beim Einrichten geprueft.
    HeaderValue::try_from(format!("{CSP}{}", access.origins().join(" ")))
        .unwrap_or(HeaderValue::from_static("default-src 'none'"))
}

async fn feed(State(m): State<Arc<Monitor>>, Path(file): Path<String>) -> ApiResult<Response> {
    let found = file.strip_suffix(".xml").and_then(|slug| m.feed(slug));
    let missing = || ApiError::new(StatusCode::NOT_FOUND, "Diesen Feed gibt es nicht.");
    let kind = [(header::CONTENT_TYPE, "application/rss+xml; charset=utf-8")];
    Ok((kind, found.ok_or_else(missing)?).into_response())
}

async fn picture(State(m): State<Arc<Monitor>>, Path(id): Path<String>) -> ApiResult<Response> {
    let missing = || ApiError::new(StatusCode::NOT_FOUND, "Dieses Bild gibt es nicht.");
    let (kind, file) = m.picture(&id).ok_or_else(missing)?;
    Ok(([(header::CONTENT_TYPE, kind)], file).into_response())
}

async fn current(State(m): State<Arc<Monitor>>) -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "application/json")], m.page())
}

async fn harden(State(a): State<Arc<Access>>, req: Request, next: Next) -> Response {
    // Auch Fehler: Ein Zwischenspeicher gaebe sie sonst an Gaeste mit gueltigem Link weiter.
    let store = match req.uri().path() {
        "/queue.json" => "no-store",
        // Kurz genug, dass eine Stoerung sofort zu sehen ist.
        _ => "public, max-age=10",
    };
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    h.insert(header::CONTENT_SECURITY_POLICY, csp(&a));
    for (name, value) in [
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::CACHE_CONTROL, store),
    ] {
        h.insert(name, HeaderValue::from_static(value));
    }
    res
}
