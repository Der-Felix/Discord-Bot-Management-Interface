//! Einstellungen je Server: Kanäle, Rollen und die Formulare der Module.
use std::time::Duration;

use super::{
    parse,
    sounds::{place, sync, Place},
    ApiError, ApiResult, Arc, Extension, Json, JsonRejection, Manager, Path, State, StatusCode,
};
use crate::discord::{
    feeds, remote,
    settings::{choices, rules, view, Form, Places, FORMS},
    sounds::names_for,
    Rank,
};
use serde_json::{json, Value};
use serenity::all::{Http, UserId};

/// Viele eigene Befehle und Antworten ergeben ein langes Formular.
pub(super) const MAX: usize = 2 * 1024 * 1024;

fn bad(text: impl Into<String>) -> ApiError {
    ApiError::new(StatusCode::BAD_REQUEST, text)
}

fn gateway(text: String) -> ApiError {
    ApiError::new(StatusCode::BAD_GATEWAY, text)
}

/// Fragt Discord direkt, damit auch ein gestoppter Bot eingestellt werden kann.
async fn places(
    m: &Manager,
    (bot, user, guild, _): &Place,
    guest: Option<Extension<Rank>>,
) -> ApiResult<(Http, Places)> {
    let Some(token) = bot.token() else {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "Für diesen Bot ist kein Token hinterlegt.",
        ));
    };
    let http = m.http(&token);
    let found = Places::fetch_for(&http, *user, *guild, guest.map(|Extension(rank)| rank));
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
    guest: Option<Extension<Rank>>,
    Path((id, server)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let place = place(&m, &id, &server)?;
    let (_, places) = places(&m, &place, guest).await?;
    let settings = view(&place.0.store(), place.2);
    Ok(Json(
        json!({ "places": places, "settings": settings, "choices": choices() }),
    ))
}

/// Die Filter von AutoMod. Sie stehen bei Discord und werden nur geholt, wenn sie
/// jemand sehen will.
pub(super) async fn filters(
    State(m): State<Arc<Manager>>,
    Path((id, server)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let place = place(&m, &id, &server)?;
    let (http, _) = places(&m, &place, None).await?;
    Ok(Json(rules(&http, place.2).await.map_err(gateway)?))
}

fn musical((bot, ..): &Place) -> ApiResult<()> {
    match bot.has("music") {
        true => Ok(()),
        false => Err(ApiError::new(
            StatusCode::CONFLICT,
            "Bei diesem Bot ist Musik nicht eingeschaltet.",
        )),
    }
}

fn conflict(text: String) -> ApiError {
    ApiError::new(StatusCode::CONFLICT, text)
}

/// Was gerade läuft und was wartet.
pub(super) async fn music(
    State(m): State<Arc<Manager>>,
    Path((id, server)): Path<(String, String)>,
) -> ApiResult<Json<remote::State>> {
    let place = place(&m, &id, &server)?;
    musical(&place)?;
    let state = remote::state(&place.0, place.2).await;
    Ok(Json(state.map_err(conflict)?))
}

/// Steuert die Wiedergabe und antwortet mit dem neuen Stand.
pub(super) async fn steer(
    State(m): State<Arc<Manager>>,
    Path((id, server)): Path<(String, String)>,
    body: Result<Json<remote::Order>, JsonRejection>,
) -> ApiResult<Json<remote::State>> {
    let place = place(&m, &id, &server)?;
    let order = parse(body)?;
    musical(&place)?;
    finish(async move {
        let done = remote::act(&place.0, place.2, order).await;
        done.map_err(conflict)?;
        let state = remote::state(&place.0, place.2).await;
        Ok(Json(state.map_err(conflict)?))
    })
    .await
}

pub(super) async fn save(
    State(m): State<Arc<Manager>>,
    guest: Option<Extension<Rank>>,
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
        let (http, mut places) = places(&m, &place, guest).await?;
        let (store, guild) = (place.0.store(), place.2);
        places.sounds = names_for(place.1, guild).await;
        form.apply(&store, &http, guild, &places)
            .await
            .map_err(bad)?;
        if module == "custom" {
            sync(place).await;
        }
        Ok(Json(view(&store, guild)))
    })
    .await
}

fn user(raw: &str) -> ApiResult<UserId> {
    let id = raw.parse().ok().filter(|id| *id > 0 && *id != u64::MAX);
    let missing = || bad("Das ist keine Nummer eines Discord-Kontos.");
    id.map(UserId::new).ok_or_else(missing)
}

/// Was der Bot auf diesem Server über ein Mitglied gespeichert hat.
pub(super) async fn member(
    State(m): State<Arc<Manager>>,
    Path((id, server, raw)): Path<(String, String, String)>,
) -> ApiResult<Json<Value>> {
    let (bot, _, guild, _) = place(&m, &id, &server)?;
    let about = bot.store().about_member(guild, user(&raw)?);
    Ok(Json(json!({ "about": about })))
}

/// Löscht alles davon, auch Verwarnungen. Darüber entscheidet die Serverleitung.
pub(super) async fn forget_member(
    State(m): State<Arc<Manager>>,
    Path((id, server, raw)): Path<(String, String, String)>,
) -> ApiResult<StatusCode> {
    let (bot, _, guild, _) = place(&m, &id, &server)?;
    bot.store().forget_member(guild, user(&raw)?, true);
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn subscribe(
    State(m): State<Arc<Manager>>,
    guest: Option<Extension<Rank>>,
    Path((id, server)): Path<(String, String)>,
    body: Result<Json<feeds::Form>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    let place = place(&m, &id, &server)?;
    let form = parse(body)?;
    form.check().map_err(bad)?;
    finish(async move {
        let (_, places) = places(&m, &place, guest).await?;
        let (store, guild) = (place.0.store(), place.2);
        feeds::add(&id, &store, guild, form, &places)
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
