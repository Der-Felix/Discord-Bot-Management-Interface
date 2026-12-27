//! Benutzerverwaltung fuer Admins und die Freigaben eines Bots.

use std::sync::Arc;

use axum::{
    extract::{rejection::JsonRejection, Path, State},
    http::StatusCode,
    routing::{delete, get, post, put},
    Extension, Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};

use super::{parse, Access, ApiError, ApiResult, Manager};
use crate::auth::{Entry, Level, Who, MAX_OWN_BOTS};

type Input<T> = Result<Json<T>, JsonRejection>;
type Shared = State<Arc<Access>>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rights {
    admin: bool,
    bots: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Share {
    name: String,
    /// `null` nimmt die Freigabe zurueck.
    level: Option<Level>,
}

pub fn routes(access: Arc<Access>) -> Router<()> {
    Router::new()
        .route("/api/users", get(list))
        .route("/api/users/{account}", put(change).delete(remove))
        .route("/api/users/{account}/password", post(renew_password))
        .route("/api/invites", post(invite))
        .route("/api/invites/{invite}", delete(revoke))
        .route("/api/history", get(history))
        .route("/api/bots/{id}/rights", get(shares).put(share))
        .with_state(access)
}

async fn list(State(a): Shared, Extension(who): Extension<Who>) -> ApiResult<Json<Value>> {
    Ok(Json(json!({
        "me": who.id,
        "users": a.auth.accounts().await?,
        "invites": a.auth.invites().await?,
        "most_bots": MAX_OWN_BOTS,
    })))
}

async fn change(
    State(a): Shared,
    Extension(who): Extension<Who>,
    Path(account): Path<String>,
    body: Input<Rights>,
) -> ApiResult<StatusCode> {
    let Rights { admin, bots } = parse(body)?;
    let name = a.auth.change_account(account, admin, bots).await?;
    let what = match admin {
        true => format!("{name} ist Admin"),
        false => format!("{name} ist Benutzer, eigene Bots: {bots}"),
    };
    a.auth.record(&who.name, "", what).await;
    Ok(StatusCode::NO_CONTENT)
}

/// Fuer das eigene Konto gibt es andere Wege, hier waere es ein Versehen.
fn not_me(who: &Who, account: &str) -> ApiResult<()> {
    match who.id == account {
        true => Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Das geht nicht mit deinem eigenen Konto.",
        )),
        false => Ok(()),
    }
}

async fn remove(
    State(a): Shared,
    Extension(who): Extension<Who>,
    Path(account): Path<String>,
) -> ApiResult<StatusCode> {
    not_me(&who, &account)?;
    let name = a.auth.remove_account(account).await?;
    let what = format!("Konto {name} gelöscht");
    a.auth.record(&who.name, "", what).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn renew_password(
    State(a): Shared,
    Extension(who): Extension<Who>,
    Path(account): Path<String>,
) -> ApiResult<Json<Value>> {
    not_me(&who, &account)?;
    let (name, token) = a.auth.renew_password(account).await?;
    let what = format!("Passwort von {name} zurückgesetzt");
    a.auth.record(&who.name, "", what).await;
    Ok(Json(a.link(&format!("reset={token}"))))
}

async fn invite(
    State(a): Shared,
    Extension(who): Extension<Who>,
    body: Input<Rights>,
) -> ApiResult<Json<Value>> {
    let Rights { admin, bots } = parse(body)?;
    let token = a.auth.invite(admin, bots).await?;
    let what = match admin {
        true => "Einladung für einen Admin erstellt",
        false => "Einladung erstellt",
    };
    a.auth.record(&who.name, "", what).await;
    Ok(Json(a.link(&format!("invite={token}"))))
}

async fn revoke(
    State(a): Shared,
    Extension(who): Extension<Who>,
    Path(invite): Path<String>,
) -> ApiResult<StatusCode> {
    a.auth.revoke_invite(invite).await?;
    a.auth
        .record(&who.name, "", "Einladung zurückgezogen")
        .await;
    Ok(StatusCode::NO_CONTENT)
}

async fn history(State(a): Shared) -> ApiResult<Json<Vec<Entry>>> {
    Ok(Json(a.auth.history().await?))
}

async fn all_shares(a: &Access, bot: String) -> ApiResult<Json<Value>> {
    let all = a.auth.shares(bot).await?.into_iter();
    let all = all.map(|(name, level)| json!({ "name": name, "level": level }));
    Ok(Json(all.collect()))
}

async fn shares(
    State(a): Shared,
    Extension(m): Extension<Arc<Manager>>,
    Path(bot): Path<String>,
) -> ApiResult<Json<Value>> {
    m.get(&bot)?;
    all_shares(&a, bot).await
}

async fn share(
    State(a): Shared,
    Extension(m): Extension<Arc<Manager>>,
    Extension(who): Extension<Who>,
    Path(bot): Path<String>,
    body: Input<Share>,
) -> ApiResult<Json<Value>> {
    let Share { name, level } = parse(body)?;
    let title = m.get(&bot)?.config().name.clone();
    let name = a.auth.share(who.admin, bot.clone(), name, level).await?;
    let what = match level {
        Some(Level::Owner) => format!("Gehört jetzt auch {name}"),
        Some(Level::Edit) => format!("Freigegeben für {name}: Verwalten"),
        Some(Level::View) => format!("Freigegeben für {name}: Ansehen"),
        None => format!("Freigabe für {name} beendet"),
    };
    a.auth.record(&who.name, &title, what).await;
    all_shares(&a, bot).await
}
