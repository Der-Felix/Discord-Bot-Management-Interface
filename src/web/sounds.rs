//! Soundboard eines Servers in der Weboberflaeche.
use super::{ApiError, ApiResult, Arc, Json, Manager, Path, State, StatusCode};
use crate::{
    discord::sounds,
    journal::{self, Here},
    manager::Status,
};
use axum::{body::Bytes, extract::rejection::BytesRejection};
use serenity::all::{ApplicationId, GuildId, Http, UserId};

pub(super) const MAX: usize = 25 * 1024 * 1024;

pub(super) type Place = (Arc<crate::manager::Bot>, UserId, GuildId, Option<u64>);

pub(super) fn place(m: &Manager, id: &str, server: &str) -> ApiResult<Place> {
    let bot = m.get(id)?;
    let guild = server.parse().ok().filter(|g| *g != 0);
    let found = guild.and_then(|g| Some((g, bot.on_server(g)?)));
    let Some((guild, (user, application))) = found else {
        let text = "Der Bot ist mit diesem Server nicht verbunden. Starte ihn zuerst.";
        return Err(ApiError::new(StatusCode::NOT_FOUND, text));
    };
    Ok((bot, UserId::new(user), GuildId::new(guild), application))
}

/// Meldet die eigenen Befehle neu an. Ohne Verbindung geschieht das beim Start.
pub(super) async fn sync((bot, user, guild, application): Place) {
    let (Some(token), Some(application)) = (bot.token(), application) else {
        return;
    };
    if bot.view().status != Status::Online {
        return;
    }
    let http = Http::new(token.expose());
    http.set_application_id(ApplicationId::new(application));
    let custom = crate::discord::custom_commands(&bot, guild);
    let here = Here::new(&bot).on(Some(guild));
    let sync = sounds::sync(&http, user, guild, bot.has("music"), custom);
    journal::within(Some(here), sync).await;
}

pub(super) async fn list(
    State(m): State<Arc<Manager>>,
    Path((id, server)): Path<(String, String)>,
) -> ApiResult<Json<Vec<String>>> {
    let (_, user, guild, _) = place(&m, &id, &server)?;
    Ok(Json(sounds::names_for(user, guild).await))
}

pub(super) async fn add(
    State(m): State<Arc<Manager>>,
    Path((id, server, name)): Path<(String, String, String)>,
    body: Result<Bytes, BytesRejection>,
) -> ApiResult<Json<Vec<String>>> {
    let place = place(&m, &id, &server)?;
    let bad = |text: String| ApiError::new(StatusCode::BAD_REQUEST, text);
    let data =
        body.map_err(|e| ApiError::new(e.status(), "Die Datei darf höchstens 25 MiB groß sein."))?;
    if data.is_empty() {
        return Err(bad("Wähle eine Audio- oder Videodatei aus.".into()));
    }
    let (user, guild) = (place.1, place.2);
    sounds::add_file(user, guild, &name, &data)
        .await
        .map_err(bad)?;
    sync(place).await;
    Ok(Json(sounds::names_for(user, guild).await))
}

pub(super) async fn remove(
    State(m): State<Arc<Manager>>,
    Path((id, server, name)): Path<(String, String, String)>,
) -> ApiResult<Json<Vec<String>>> {
    let place = place(&m, &id, &server)?;
    let (user, guild) = (place.1, place.2);
    if !sounds::delete(user, guild, &name).await {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "Diesen Sound gibt es nicht.",
        ));
    }
    sync(place).await;
    Ok(Json(sounds::names_for(user, guild).await))
}
