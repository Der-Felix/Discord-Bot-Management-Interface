//! Einstellungen je Server: Kanäle, Rollen und die Formulare der Module.
use std::time::Duration;

use super::{
    parse,
    sounds::{place, Place},
    ApiError, ApiResult, Arc, Json, JsonRejection, Manager, Path, State, StatusCode,
};
use crate::discord::{
    feeds,
    settings::{view, Form, Places, FORMS},
};
use serde_json::{json, Value};
use serenity::all::Http;

fn bad(text: impl Into<String>) -> ApiError {
    ApiError::new(StatusCode::BAD_REQUEST, text)
}

/// Fragt Discord direkt, damit auch ein gestoppter Bot eingestellt werden kann.
async fn places((bot, user, guild, _): &Place) -> ApiResult<(Http, Places)> {
    let Some(token) = bot.token() else {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "Für diesen Bot ist kein Token hinterlegt.",
        ));
    };
    let gateway = |text: String| ApiError::new(StatusCode::BAD_GATEWAY, text);
    let http = Http::new(token.expose());
    let found = Places::fetch(&http, *user, *guild);
    match tokio::time::timeout(Duration::from_secs(15), found).await {
        Ok(Ok(places)) => Ok((http, places)),
        Ok(Err(text)) => Err(gateway(text)),
        Err(_) => Err(gateway("Discord antwortet gerade nicht.".into())),
    }
}

/// Führt die Änderung zu Ende, auch wenn der Browser die Anfrage abbricht.
pub(super) async fn finish<T: Send + 'static>(
    action: impl std::future::Future<Output = ApiResult<T>> + Send + 'static,
) -> ApiResult<T> {
    tokio::spawn(action).await.unwrap_or_else(|_| {
        Err(ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Interner Fehler.",
        ))
    })
}

pub(super) async fn show(
    State(m): State<Arc<Manager>>,
    Path((id, server)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let place = place(&m, &id, &server)?;
    let (_, places) = places(&place).await?;
    let settings = view(&place.0.store(), place.2);
    Ok(Json(json!({ "places": places, "settings": settings })))
}

pub(super) async fn save(
    State(m): State<Arc<Manager>>,
    Path((id, server, module)): Path<(String, String, String)>,
    body: Result<Json<Value>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    let place = place(&m, &id, &server)?;
    if !FORMS.contains(&module.as_str()) {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "Dieses Modul hat kein Formular.",
        ));
    }
    let form = Form::parse(&module, parse(body)?).ok_or_else(|| bad("Ungültige Einstellungen."))?;
    finish(async move {
        let (http, places) = places(&place).await?;
        let (store, guild) = (place.0.store(), place.2);
        form.apply(&store, &http, guild, &places)
            .await
            .map_err(bad)?;
        Ok(Json(view(&store, guild)))
    })
    .await
}

pub(super) async fn subscribe(
    State(m): State<Arc<Manager>>,
    Path((id, server)): Path<(String, String)>,
    body: Result<Json<feeds::Form>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    let place = place(&m, &id, &server)?;
    let form = parse(body)?;
    form.check().map_err(bad)?;
    finish(async move {
        let (_, places) = places(&place).await?;
        let (store, guild) = (place.0.store(), place.2);
        feeds::add(&store, guild, form, &places)
            .await
            .map_err(bad)?;
        Ok(Json(view(&store, guild)))
    })
    .await
}

pub(super) async fn unsubscribe(
    State(m): State<Arc<Manager>>,
    Path((id, server, number)): Path<(String, String, String)>,
) -> ApiResult<Json<Value>> {
    let (bot, _, guild, _) = place(&m, &id, &server)?;
    let store = bot.store();
    let gone = number
        .parse()
        .is_ok_and(|n| feeds::remove(&store, guild, n));
    if !gone {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "Dieses Abo gibt es nicht.",
        ));
    }
    Ok(Json(view(&store, guild)))
}
