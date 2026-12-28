//! Rechtstexte fuer alle und die Sicherung an einem zweiten Ort fuer Admins.

use std::sync::Arc;

use axum::{
    extract::{rejection::JsonRejection, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Extension, Json, Router,
};
use serde_json::{json, Value};

use super::{asset, parse, Access, ApiError, ApiResult};
use crate::{
    auth::Who,
    fleet::Bots,
    legal::{self, Facts, Operator, Texts},
    offsite::{self, Offsite, View},
    uptime::Monitor,
};

type Input<T> = Result<Json<T>, JsonRejection>;
type Shared = State<Arc<Access>>;
type Me = Extension<Who>;

/// Die beiden Seiten. Es gibt sie am Dashboard und an der Statusseite.
pub fn pages<S: Clone + Send + Sync + 'static>(access: Arc<Access>) -> Router<S> {
    let imprint = |State(a): Shared| async move {
        let texts = a.texts().await?;
        ApiResult::Ok(html(legal::page("Impressum", &texts.imprint)))
    };
    let privacy = |State(a): Shared| async move {
        let texts = a.texts().await?;
        ApiResult::Ok(html(legal::page("Datenschutz", &texts.privacy)))
    };
    let css = include_bytes!("../../web/status.css");
    Router::new()
        .route("/status.css", get(|| asset("text/css; charset=utf-8", css)))
        .route(legal::IMPRINT, get(imprint))
        .route(legal::PRIVACY, get(privacy))
        .with_state(access)
}

pub fn html(text: String) -> Response {
    ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], text).into_response()
}

pub fn routes(access: Arc<Access>) -> Router {
    Router::new()
        .route("/api/legal", get(show).put(save))
        .route("/api/legal/draft", post(draft))
        .route("/api/offsite", get(backup).put(set_up).delete(stop))
        .route("/api/offsite/run", post(run))
        .with_state(access)
}

async fn show(State(a): Shared) -> ApiResult<Json<Texts>> {
    Ok(Json((*a.texts().await?).clone()))
}

async fn save(State(a): Shared, Extension(who): Me, body: Input<Texts>) -> ApiResult<StatusCode> {
    let texts = parse(body)?.check();
    let texts = texts.map_err(|text| ApiError::new(StatusCode::BAD_REQUEST, text))?;
    a.set_texts(texts).await?;
    a.auth
        .log(&who, "", "Impressum und Datenschutzerklärung geändert")
        .await;
    Ok(StatusCode::NO_CONTENT)
}

/// Ein Entwurf, der zu den eingeschalteten Funktionen passt. Gespeichert wird nichts.
async fn draft(
    State(a): Shared,
    Extension(bots): Extension<Bots>,
    Extension(monitor): Extension<Arc<Monitor>>,
    body: Input<Operator>,
) -> ApiResult<Json<Texts>> {
    let operator = parse(body)?;
    let all = bots.list().await;
    let uses = |module: &str| all.iter().any(|b| b.modules.iter().any(|m| m == module));
    let offsite = match a.offsite.get() {
        Some(offsite) => offsite.view().await?.on,
        None => false,
    };
    let facts = Facts {
        ai: uses("ai"),
        translate: uses("translate"),
        voice: uses("voice"),
        feeds: uses("feeds"),
        mail: a.auth.mailer().await?.is_some(),
        guests: a.auth.discord().await?.is_some(),
        offsite,
        status_page: monitor.has_public().await?,
    };
    let texts = legal::draft(&operator, facts);
    Ok(Json(texts.map_err(|text| {
        ApiError::new(StatusCode::BAD_REQUEST, text)
    })?))
}

fn place(a: &Access) -> ApiResult<Arc<Offsite>> {
    let missing = || {
        let text = "Sicherungen an einem zweiten Ort gibt es hier nicht.";
        ApiError::new(StatusCode::SERVICE_UNAVAILABLE, text)
    };
    a.offsite.get().cloned().ok_or_else(missing)
}

async fn backup(State(a): Shared) -> ApiResult<Json<View>> {
    Ok(Json(place(&a)?.view().await?))
}

/// Sichert zur Probe sofort und antwortet beim ersten Mal mit dem Schluessel.
async fn set_up(
    State(a): Shared,
    Extension(who): Me,
    body: Input<offsite::New>,
) -> ApiResult<Json<Value>> {
    let (place, new) = (place(&a)?, parse(body)?);
    super::settings::finish(async move {
        let key = place.set_up(new).await?;
        a.auth
            .log(&who, "", "Sicherung an einem zweiten Ort eingerichtet")
            .await;
        Ok(Json(json!({ "key": key })))
    })
    .await
}

async fn stop(State(a): Shared, Extension(who): Me) -> ApiResult<StatusCode> {
    place(&a)?.stop().await?;
    a.auth
        .log(&who, "", "Sicherung an einem zweiten Ort ausgeschaltet")
        .await;
    Ok(StatusCode::NO_CONTENT)
}

async fn run(State(a): Shared) -> ApiResult<Json<View>> {
    let place = place(&a)?;
    super::settings::finish(async move {
        place.run_now().await?;
        Ok(Json(place.view().await?))
    })
    .await
}
