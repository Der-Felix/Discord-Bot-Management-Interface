//! Was Besucher ohne Anmeldung an der Adresse des Dashboards zuerst sehen.
//!
//! Ueblich ist die Anmeldung. Ein Admin kann stattdessen eine schlichte Seite oder die
//! oeffentlichen Bots zeigen. Die Anmeldung bleibt dann unter `/anmelden`.

use std::sync::Arc;

use axum::{
    extract::{rejection::JsonRejection, Path, Request, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Extension, Json, Router,
};
use serde::{Deserialize, Serialize};

use super::{legal, parse, Access, ApiError, ApiResult};
use crate::{auth::Who, legal::links, uptime::Monitor};

pub const ENTER: &str = "/anmelden";
/// Ohne Anmeldung erreichbar, solange die Startseite die Bots zeigt.
const OPEN: [&str; 2] = ["/bot/", "/bild/"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Front {
    #[default]
    Login,
    /// Nur, welches Programm hier laeuft.
    About,
    /// Die Bots, die auch auf der Statusseite stehen.
    Bots,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Choice {
    front: Front,
}

type Shared = State<(Arc<Access>, Arc<Monitor>)>;

pub fn is_open(path: &str) -> bool {
    let id = OPEN.iter().find_map(|start| path.strip_prefix(start));
    id.is_some_and(|id| !id.is_empty() && !id.contains('/'))
}

pub fn routes(access: Arc<Access>, monitor: Arc<Monitor>) -> Router {
    Router::new()
        .route("/", get(start))
        .route(ENTER, get(|| async { dashboard() }))
        .route("/bot/{id}", get(one))
        .route("/bild/{id}", get(picture))
        .route("/status.json", get(current))
        .route(
            "/status.js",
            get(|| {
                let js = include_bytes!("../../web/status.js");
                super::asset("text/javascript; charset=utf-8", js)
            }),
        )
        .route("/api/front", get(show).put(save))
        .with_state((access, monitor))
}

fn dashboard() -> Response {
    let page = include_str!("../../web/index.html");
    ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], page).into_response()
}

/// Wer angemeldet ist, bekommt das Dashboard. Eine Adresse mit Fragezeichen kommt von der
/// Anmeldung bei Discord zurueck, und vor dem ersten Konto gibt es nichts zu zeigen.
async fn start(State((a, m)): Shared, headers: HeaderMap, req: Request) -> ApiResult<Response> {
    let front = a.front().await?;
    if front == Front::Login
        || req.uri().query().is_some()
        || a.is_known(&headers).await?
        || !a.auth.has_accounts().await?
    {
        return Ok(dashboard());
    }
    match front {
        Front::Bots => bots(&a, &m).await,
        _ => {
            let texts = a.texts().await?;
            let page = include_str!("../../web/front.html");
            Ok(legal::html(page.replace("<!-- links -->", &links(&texts))))
        }
    }
}

/// Dieselbe Seite wie auf dem eigenen Port, nur mit einem Weg zur Anmeldung.
async fn bots(a: &Access, m: &Monitor) -> ApiResult<Response> {
    let texts = a.texts().await?;
    // Warteschlange und Feeds gibt es nur an der Adresse der Statusseite. Sie ist geprueft.
    let place = m.url().unwrap_or_default();
    let page = include_str!("../../web/status.html")
        .replacen(
            "<html ",
            &format!("<html data-enter data-bots=\"/bot/\" data-place=\"{place}\" "),
            1,
        )
        .replace(
            "<!-- enter -->",
            &format!("<a class=\"enter\" href=\"{ENTER}\">Anmelden</a>"),
        )
        .replace("<!-- links -->", &links(&texts));
    Ok(legal::html(page))
}

/// Wo Besucher die oeffentlichen Bots finden.
pub struct Place {
    /// Die Seite mit allen Bots, ohne Schraegstrich am Ende.
    pub all: String,
    /// Davor gehoert die Nummer eines Bots.
    pub bots: String,
    /// Nur auf dem Geraet selbst zu erreichen.
    pub local: bool,
    /// Es ist die Adresse des Dashboards. Das laesst sich nicht einbetten.
    pub front: bool,
}

/// Die eigene Adresse der Statusseite. Ohne sie das Dashboard, wenn seine Startseite die
/// Bots zeigt, sonst bleibt nur das Geraet selbst.
pub async fn place(a: &Access, m: &Monitor) -> ApiResult<Place> {
    let own = match m.url() {
        None if a.front().await? == Front::Bots => a.own(),
        _ => None,
    };
    let front = own.is_some();
    let all = own.map_or_else(|| m.home(), |own| format!("https://{own}"));
    Ok(Place {
        bots: format!("{all}{}", if front { "/bot/" } else { "/" }),
        all,
        local: !front && m.url().is_none(),
        front,
    })
}

async fn only_with_bots(a: &Access) -> ApiResult<()> {
    match a.front().await? {
        Front::Bots => Ok(()),
        _ => Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "Diese Seite gibt es nicht.",
        )),
    }
}

async fn one(State((a, m)): Shared, Path(id): Path<String>) -> ApiResult<Response> {
    only_with_bots(&a).await?;
    match m.is_shown(&id) {
        true => bots(&a, &m).await,
        false => {
            let text = "Dieser Bot steht nicht auf der Statusseite.";
            Err(ApiError::new(StatusCode::NOT_FOUND, text))
        }
    }
}

async fn picture(State((a, m)): Shared, Path(id): Path<String>) -> ApiResult<Response> {
    only_with_bots(&a).await?;
    let missing = || ApiError::new(StatusCode::NOT_FOUND, "Dieses Bild gibt es nicht.");
    let (kind, file) = m.picture(&id).ok_or_else(missing)?;
    Ok(([(header::CONTENT_TYPE, kind)], file).into_response())
}

async fn current(State((a, m)): Shared) -> ApiResult<Response> {
    only_with_bots(&a).await?;
    Ok(([(header::CONTENT_TYPE, "application/json")], m.page()).into_response())
}

async fn show(State((a, _)): Shared) -> ApiResult<Json<Choice>> {
    let front = a.front().await?;
    Ok(Json(Choice { front }))
}

async fn save(
    State((a, _)): Shared,
    Extension(who): Extension<Who>,
    body: Result<Json<Choice>, JsonRejection>,
) -> ApiResult<StatusCode> {
    let Choice { front } = parse(body)?;
    a.set_front(front).await?;
    let what = match front {
        Front::Login => "Startseite zeigt die Anmeldung",
        Front::About => "Startseite zeigt nur den Namen des Programms",
        Front::Bots => "Startseite zeigt die öffentlichen Bots",
    };
    a.auth.log(&who, "", what).await;
    Ok(StatusCode::NO_CONTENT)
}
