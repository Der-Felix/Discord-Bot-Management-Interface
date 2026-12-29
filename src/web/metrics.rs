//! Messwerte und Statistiken im Dashboard, siehe `crate::metrics`.
use std::sync::Arc;

use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::get,
    Extension, Json, Router,
};

use super::{Access, ApiError, ApiResult, Bots};
use crate::{
    auth::{Level, Who},
    metrics::{Asked, Report, Span},
};

pub(super) fn routes() -> Router<Bots> {
    Router::new()
        .route("/api/metrics/{span}", get(all))
        .route("/api/bots/{id}/metrics/{span}", get(one))
}

/// Alle Bots, die dieses Konto sieht.
async fn all(
    State(m): State<Bots>,
    Extension(a): Extension<Arc<Access>>,
    Extension(who): Extension<Who>,
    Path(span): Path<String>,
) -> ApiResult<Json<Report>> {
    report(m, a, who, &span, None).await
}

/// `login::require` laesst hier nur durch, wer den Bot sehen darf.
async fn one(
    State(m): State<Bots>,
    Extension(a): Extension<Arc<Access>>,
    Extension(who): Extension<Who>,
    Path((id, span)): Path<(String, String)>,
) -> ApiResult<Json<Report>> {
    report(m, a, who, &span, Some(id)).await
}

async fn report(
    m: Bots,
    a: Arc<Access>,
    who: Who,
    span: &str,
    only: Option<String>,
) -> ApiResult<Json<Report>> {
    let unknown = || ApiError::new(StatusCode::NOT_FOUND, "Diesen Zeitraum gibt es nicht.");
    let span = Span::parse(span).ok_or_else(unknown)?;
    let rights = match who.admin {
        true => Default::default(),
        false => a.auth.rights(who.id.clone()).await?,
    };
    let level = |id: &str| match who.admin {
        true => Some(Level::Owner),
        false => rights.of(id),
    };
    let bots = m.list().await.into_iter();
    let bots = bots.filter(|bot| only.as_ref().is_none_or(|id| *id == bot.id));
    let bots: Vec<_> = bots
        .filter_map(|bot| {
            let level = level(&bot.id)?;
            Some(Asked {
                id: bot.id,
                name: bot.name,
                // Welche Befehle liefen, zeigt sonst nur das Protokoll, und das braucht dasselbe.
                named: level >= Level::Edit,
            })
        })
        .collect();
    if only.is_some() && bots.is_empty() {
        return Err(crate::manager::ManagerError::NotFound.into());
    }
    // Dieselbe Regel wie bei `/api/system`.
    let server = who.admin || a.auth.limits().await?.load;
    let text = "Messwerte gibt es gerade nicht.";
    let metrics = a.metrics.get();
    let metrics = metrics.ok_or_else(|| ApiError::new(StatusCode::SERVICE_UNAVAILABLE, text))?;
    let found = metrics.report(span, bots, server).await;
    found.map(Json).map_err(|e| {
        tracing::error!("Die Messwerte sind nicht lesbar: {e}");
        let text =
            "Die Messwerte sind gerade nicht lesbar. Näheres steht im Protokoll des Servers.";
        ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, text)
    })
}
