//! Verfuegbarkeit im Dashboard und die oeffentliche Statusseite.
//!
//! Die Seite laeuft auf einem eigenen Port. Dort gibt es weder Anmeldung noch
//! Schreibzugriff, und jede Antwort liegt schon fertig bereit.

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

use super::{asset, legal, parse, Access, ApiError, ApiResult, Bots};
use crate::legal::links;
use crate::uptime::{Error, Monitor, NewIncident};

/// Einbetten darf die Seite nur das eigene Dashboard, das sie so von aussen zeigt.
const CSP: &str = "default-src 'self'; object-src 'none'; base-uri 'none'; form-action 'none'; \
                   frame-ancestors ";

type Input<T> = Result<Json<T>, JsonRejection>;
type Shared = Extension<Arc<Monitor>>;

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

async fn details(Extension(m): Shared, Path(bot): Path<String>) -> ApiResult<Json<Value>> {
    let details = m.details(&bot).await?;
    let start = m.home();
    Ok(Json(json!({
        "details": details,
        "link": format!("{start}/{bot}"),
        "all": start,
        "local": m.url().is_none(),
    })))
}

async fn show(
    Extension(m): Shared,
    Path(bot): Path<String>,
    body: Input<Shown>,
) -> ApiResult<Json<Value>> {
    m.show(&bot, parse(body)?.shown).await?;
    details(Extension(m), Path(bot)).await
}

async fn set_hook(
    Extension(m): Shared,
    Path(bot): Path<String>,
    body: Input<Hook>,
) -> ApiResult<Json<Value>> {
    m.set_hook(&bot, &parse(body)?.url).await?;
    details(Extension(m), Path(bot)).await
}

async fn add(
    Extension(m): Shared,
    Path(bot): Path<String>,
    body: Input<NewIncident>,
) -> ApiResult<Json<Value>> {
    m.add_incident(&bot, parse(body)?).await?;
    details(Extension(m), Path(bot)).await
}

/// Eine Zahl, die keine ist, meint eine Meldung, die es nicht gibt.
fn number(raw: &str) -> ApiResult<i64> {
    raw.parse().map_err(|_| Error::Missing.into())
}

async fn end(
    Extension(m): Shared,
    Path((bot, incident)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    m.end_incident(&bot, number(&incident)?).await?;
    details(Extension(m), Path(bot)).await
}

async fn remove(
    Extension(m): Shared,
    Path((bot, incident)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    m.remove_incident(&bot, number(&incident)?).await?;
    details(Extension(m), Path(bot)).await
}

/// Die oeffentliche Seite. `/` zeigt alle freigegebenen Bots, `/{id}` nur einen.
pub fn status_page(monitor: Arc<Monitor>, access: Arc<Access>) -> Router {
    let own = access.clone();
    let page = || async move {
        let texts = own.texts().await?;
        let page = include_str!("../../web/status.html");
        ApiResult::Ok(legal::html(page.replace("<!-- links -->", &links(&texts))))
    };

    let js = include_bytes!("../../web/status.js");
    let theme = include_bytes!("../../web/theme.js");
    let script = "text/javascript; charset=utf-8";
    Router::new()
        .route("/", get(page.clone()))
        .route("/{id}", get(page))
        .merge(legal::pages(access.clone()))
        .route("/status.json", get(current))
        .route("/feed/{file}", get(feed))
        .route("/status.js", get(move || asset(script, js)))
        .route("/theme.js", get(move || asset(script, theme)))
        .merge(super::shared_files())
        .fallback(|| async { ApiError::new(StatusCode::NOT_FOUND, "Nicht gefunden.") })
        .layer(DefaultBodyLimit::max(0))
        .layer(middleware::from_fn_with_state(csp(&access), harden))
        .with_state(monitor)
}

fn csp(access: &Access) -> HeaderValue {
    // Die Adressen sind schon beim Start geprueft.
    HeaderValue::try_from(format!("{CSP}{}", access.origins().join(" ")))
        .unwrap_or(HeaderValue::from_static("default-src 'none'"))
}

async fn feed(State(m): State<Arc<Monitor>>, Path(file): Path<String>) -> ApiResult<Response> {
    let found = file.strip_suffix(".xml").and_then(|slug| m.feed(slug));
    let missing = || ApiError::new(StatusCode::NOT_FOUND, "Diesen Feed gibt es nicht.");
    let kind = [(header::CONTENT_TYPE, "application/rss+xml; charset=utf-8")];
    Ok((kind, found.ok_or_else(missing)?).into_response())
}

async fn current(State(m): State<Arc<Monitor>>) -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "application/json")], m.page())
}

async fn harden(State(csp): State<HeaderValue>, req: Request, next: Next) -> Response {
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    h.insert(header::CONTENT_SECURITY_POLICY, csp);
    for (name, value) in [
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::REFERRER_POLICY, "no-referrer"),
        // Kurz genug, dass eine Stoerung sofort zu sehen ist.
        (header::CACHE_CONTROL, "public, max-age=10"),
    ] {
        h.insert(name, HeaderValue::from_static(value));
    }
    res
}
