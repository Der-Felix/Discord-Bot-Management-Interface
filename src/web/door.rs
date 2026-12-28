//! Verwaltung: unter welcher Adresse das Dashboard von aussen erreichbar ist und mit welchem
//! Zertifikat. `login::require` laesst hier nur Admins durch.

use std::sync::Arc;

use axum::{
    extract::{rejection::JsonRejection, State},
    http::StatusCode,
    routing::get,
    Extension, Json, Router,
};

use super::{parse, settings::finish, Access, ApiError, ApiResult};
use crate::{
    auth::Who,
    door::{Door, New, View},
};

type Shared = State<Arc<Access>>;

pub fn routes(access: Arc<Access>) -> Router {
    Router::new()
        .route("/api/door", get(show).put(save).delete(forget))
        .with_state(access)
}

fn door(a: &Access) -> ApiResult<Arc<Door>> {
    let missing = || {
        let text = "Der Zugang von außen lässt sich hier nicht einstellen.";
        ApiError::new(StatusCode::SERVICE_UNAVAILABLE, text)
    };
    a.door.get().cloned().ok_or_else(missing)
}

async fn show(State(a): Shared) -> ApiResult<Json<View>> {
    Ok(Json(door(&a)?.view().await?))
}

async fn save(
    State(a): Shared,
    Extension(who): Extension<Who>,
    body: Result<Json<New>, JsonRejection>,
) -> ApiResult<Json<View>> {
    let (door, new) = (door(&a)?, parse(body)?);
    // Eine abgebrochene Anfrage laesst den Zugang nicht halb eingestellt zurueck.
    finish(async move {
        door.set(new).await?;
        a.auth.log(&who, "", "Zugang von außen geändert").await;
        Ok(Json(door.view().await?))
    })
    .await
}

async fn forget(State(a): Shared, Extension(who): Extension<Who>) -> ApiResult<Json<View>> {
    let door = door(&a)?;
    finish(async move {
        door.forget().await?;
        a.auth.log(&who, "", "Zertifikat gelöscht").await;
        Ok(Json(door.view().await?))
    })
    .await
}
