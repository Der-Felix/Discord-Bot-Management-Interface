//! Status, Aktivität und Discord-Profil eines Bots.
use super::{
    parse, settings::finish, sounds::place, ApiError, ApiResult, Arc, Json, JsonRejection, Manager,
    Path, State, StatusCode,
};
use crate::{
    discord::{
        presence::Presence,
        profile::{self, Edit, Local, LocalEdit, Profile},
    },
    manager::{Bot, BotView},
    secret::Secret,
};

/// Zwei Bilder mit je 8 MiB als Base64.
pub(super) const MAX: usize = 24 * 1024 * 1024;

fn bad(text: String) -> ApiError {
    ApiError::new(StatusCode::BAD_REQUEST, text)
}

fn gateway(text: String) -> ApiError {
    ApiError::new(StatusCode::BAD_GATEWAY, text)
}

fn token(bot: &Bot) -> ApiResult<Secret> {
    bot.token().ok_or_else(|| {
        ApiError::new(
            StatusCode::CONFLICT,
            "Für diesen Bot ist kein Token hinterlegt.",
        )
    })
}

pub(super) async fn set_presence(
    State(m): State<Arc<Manager>>,
    Path(id): Path<String>,
    body: Result<Json<Presence>, JsonRejection>,
) -> ApiResult<Json<BotView>> {
    let presence = parse(body)?.checked().map_err(bad)?;
    let bot = m.get(&id)?;
    bot.set_presence(presence);
    Ok(Json(bot.view()))
}

pub(super) async fn show(
    State(m): State<Arc<Manager>>,
    Path(id): Path<String>,
) -> ApiResult<Json<Profile>> {
    let token = token(&*m.get(&id)?)?;
    profile::show(&token).await.map(Json).map_err(gateway)
}

pub(super) async fn save(
    State(m): State<Arc<Manager>>,
    Path(id): Path<String>,
    body: Result<Json<Edit>, JsonRejection>,
) -> ApiResult<Json<BotView>> {
    let edit = parse(body)?.checked().map_err(bad)?;
    let bot = m.get(&id)?;
    let token = token(&bot)?;
    finish(async move {
        if let Some(user) = profile::save(&token, edit).await.map_err(gateway)? {
            bot.set_face(user.id.get(), user.tag(), user.avatar_url());
        }
        Ok(Json(bot.view()))
    })
    .await
}

pub(super) async fn show_local(
    State(m): State<Arc<Manager>>,
    Path((id, server)): Path<(String, String)>,
) -> ApiResult<Json<Local>> {
    let (bot, user, guild, _) = place(&m, &id, &server)?;
    let found = profile::show_local(&token(&bot)?, guild, user).await;
    found.map(Json).map_err(gateway)
}

pub(super) async fn save_local(
    State(m): State<Arc<Manager>>,
    Path((id, server)): Path<(String, String)>,
    body: Result<Json<LocalEdit>, JsonRejection>,
) -> ApiResult<Json<Local>> {
    let edit = parse(body)?.checked().map_err(bad)?;
    let (bot, user, guild, _) = place(&m, &id, &server)?;
    let token = token(&bot)?;
    finish(async move {
        let saved = profile::save_local(&token, guild, user, edit).await;
        saved.map(Json).map_err(gateway)
    })
    .await
}
