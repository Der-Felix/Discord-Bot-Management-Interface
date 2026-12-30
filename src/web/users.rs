//! Benutzerverwaltung fuer Admins und die Freigaben eines Bots.

use std::{collections::BTreeSet, sync::Arc};

use axum::{
    extract::{rejection::JsonRejection, Path, State},
    http::StatusCode,
    routing::{delete, get, post, put},
    Extension, Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};

use super::{logins, parse, Access, ApiError, ApiResult, Bots};
use crate::auth::{
    Entry, Group, Level, Limits, Mailer, NewGroup, NewInvite, NewMailer, NewRights, Notice, Who,
    MAX_OWN_BOTS,
};

type Input<T> = Result<Json<T>, JsonRejection>;
type Shared = State<Arc<Access>>;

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
        .route("/api/users/{account}/second", delete(drop_second))
        .route("/api/groups", get(groups).post(add_group))
        .route(
            "/api/groups/{group}",
            put(change_group).delete(remove_group),
        )
        .route("/api/limits", put(set_limits))
        .route(
            "/api/mailer",
            get(mailer).put(set_mailer).delete(drop_mailer),
        )
        .route("/api/invites", post(invite))
        .route("/api/invites/{invite}", delete(revoke))
        .route("/api/history", get(history))
        .route("/api/bots/{id}/rights", get(shares).put(share))
        .with_state(access)
}

async fn list(State(a): Shared, Extension(who): Extension<Who>) -> ApiResult<Json<Value>> {
    let mut users = a.auth.accounts().await?;
    let mut invites = a.auth.invites().await?;
    if !who.admin {
        // Adressen anderer Leute gehen nur Admins etwas an.
        users.iter_mut().for_each(|user| user.mail = None);
        invites.iter_mut().for_each(|invite| invite.mail = None);
    }
    Ok(Json(json!({
        "me": who.id.clone(),
        "users": users,
        "invites": invites,
        "groups": a.auth.groups_for(&who).await?,
        "shares": a.auth.shares_for(&who).await?,
        "limits": a.auth.limits().await?,
        "mail": a.auth.mailer().await?.is_some(),
        "most_bots": MAX_OWN_BOTS,
        "second": a.auth.second(who.id).await?,
    })))
}

async fn change(
    State(a): Shared,
    Extension(who): Extension<Who>,
    Path(account): Path<String>,
    body: Input<NewRights>,
) -> ApiResult<StatusCode> {
    let new = parse(body)?;
    let names = names_of(&a, &new.groups).await?;
    let mut what = match new.admin {
        true => " ist Admin".to_owned(),
        false => format!(" ist Benutzer, eigene Bots: {}", new.bots),
    };
    if !names.is_empty() {
        what += &format!(", Gruppen: {names}");
    }
    if new.expires.is_some() {
        what += ", befristet";
    }
    if new.disabled {
        what += ", gesperrt";
    }
    let name = a.auth.change_account(&who, account.clone(), new).await?;
    a.auth.log(&who, "", format!("{name}{what}")).await;
    if account != who.id {
        a.auth.notify(&account, Notice::Rights).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Die Namen der Gruppen fuer den Verlauf.
async fn names_of(a: &Access, groups: &BTreeSet<String>) -> ApiResult<String> {
    let all = a.auth.groups().await?.into_iter();
    let all = all.filter(|group| groups.contains(&group.id));
    let all: Vec<_> = all.map(|group| group.values.name).collect();
    Ok(all.join(", "))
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
    let name = a.auth.remove_account(account.clone()).await?;
    logins::forget_account(account).await;
    let what = format!("Konto {name} gelöscht");
    a.auth.log(&who, "", what).await;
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
    a.auth.log(&who, "", what).await;
    Ok(Json(a.link(&format!("reset={token}"))))
}

async fn drop_second(
    State(a): Shared,
    Extension(who): Extension<Who>,
    Path(account): Path<String>,
) -> ApiResult<StatusCode> {
    not_me(&who, &account)?;
    let name = a.auth.drop_second(account.clone()).await?;
    let what = format!("Zwei-Faktor-Anmeldung von {name} entfernt");
    a.auth.log(&who, "", what).await;
    a.auth.notify(&account, Notice::Second(false)).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn set_limits(
    State(a): Shared,
    Extension(who): Extension<Who>,
    body: Input<Limits>,
) -> ApiResult<StatusCode> {
    let new = parse(body)?;
    let old = a.auth.limits().await?;
    a.auth.set_limits(who.id.clone(), new).await?;
    let what = match (old.second, new.second) {
        (false, true) => "Zweiter Faktor ist jetzt Pflicht",
        (true, false) => "Zweiter Faktor ist jetzt freiwillig",
        _ => "Regeln für die Anmeldung geändert",
    };
    a.auth.log(&who, "", what).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn groups(State(a): Shared, Extension(who): Extension<Who>) -> ApiResult<Json<Vec<Group>>> {
    Ok(Json(a.auth.groups_for(&who).await?))
}

/// Rechte fuer Bots, die es nicht gibt, sind ein Versehen.
async fn known_bots(m: &Bots, new: &NewGroup) -> ApiResult<()> {
    let known: BTreeSet<_> = m.list().await.into_iter().map(|bot| bot.id).collect();
    match new
        .rights
        .keys()
        .all(|bot| bot == "*" || known.contains(bot))
    {
        true => Ok(()),
        false => Err(crate::manager::ManagerError::NotFound.into()),
    }
}

async fn add_group(
    State(a): Shared,
    Extension(m): Extension<Bots>,
    Extension(who): Extension<Who>,
    body: Input<NewGroup>,
) -> ApiResult<StatusCode> {
    let new = parse(body)?;
    known_bots(&m, &new).await?;
    let name = a.auth.save_group(None, new).await?;
    a.auth
        .log(&who, "", format!("Gruppe {name} angelegt"))
        .await;
    Ok(StatusCode::CREATED)
}

async fn change_group(
    State(a): Shared,
    Extension(m): Extension<Bots>,
    Extension(who): Extension<Who>,
    Path(group): Path<String>,
    body: Input<NewGroup>,
) -> ApiResult<StatusCode> {
    let new = parse(body)?;
    known_bots(&m, &new).await?;
    let name = a.auth.save_group(Some(group), new).await?;
    a.auth
        .log(&who, "", format!("Gruppe {name} geändert"))
        .await;
    Ok(StatusCode::NO_CONTENT)
}

async fn remove_group(
    State(a): Shared,
    Extension(who): Extension<Who>,
    Path(group): Path<String>,
) -> ApiResult<StatusCode> {
    let name = a.auth.remove_group(group).await?;
    a.auth
        .log(&who, "", format!("Gruppe {name} gelöscht"))
        .await;
    Ok(StatusCode::NO_CONTENT)
}

async fn mailer(State(a): Shared) -> ApiResult<Json<Option<Mailer>>> {
    Ok(Json(a.auth.mailer().await?))
}

async fn set_mailer(
    State(a): Shared,
    Extension(who): Extension<Who>,
    body: Input<NewMailer>,
) -> ApiResult<StatusCode> {
    a.auth.set_mailer(parse(body)?).await?;
    a.auth.log(&who, "", "Mailserver eingerichtet").await;
    Ok(StatusCode::NO_CONTENT)
}

async fn drop_mailer(State(a): Shared, Extension(who): Extension<Who>) -> ApiResult<StatusCode> {
    a.auth.drop_mailer().await?;
    a.auth.log(&who, "", "Mailserver entfernt").await;
    Ok(StatusCode::NO_CONTENT)
}

async fn invite(
    State(a): Shared,
    Extension(who): Extension<Who>,
    body: Input<NewInvite>,
) -> ApiResult<Json<Value>> {
    let new = parse(body)?;
    let names = names_of(&a, &new.groups).await?;
    let mut what = match new.admin {
        true => "Einladung für einen Admin erstellt".to_owned(),
        false => "Einladung erstellt".to_owned(),
    };
    if !names.is_empty() {
        what += &format!(", Gruppen: {names}");
    }
    let mail = new.mail.clone();
    let token = a.auth.invite(&who, new).await?;
    let answer = match mail {
        Some(mail) => {
            a.auth.post_invite(&who, token, &mail).await?;
            json!({ "mailed": true })
        }
        None => a.link(&format!("invite={token}")),
    };
    a.auth.log(&who, "", what).await;
    Ok(Json(answer))
}

async fn revoke(
    State(a): Shared,
    Extension(who): Extension<Who>,
    Path(invite): Path<String>,
) -> ApiResult<StatusCode> {
    a.auth.revoke_invite(&who, invite).await?;
    a.auth.log(&who, "", "Einladung zurückgezogen").await;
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
    Extension(m): Extension<Bots>,
    Path(bot): Path<String>,
) -> ApiResult<Json<Value>> {
    m.name(&bot).await?;
    all_shares(&a, bot).await
}

async fn share(
    State(a): Shared,
    Extension(m): Extension<Bots>,
    Extension(who): Extension<Who>,
    Path(bot): Path<String>,
    body: Input<Share>,
) -> ApiResult<Json<Value>> {
    let Share { name, level } = parse(body)?;
    let title = m.name(&bot).await?;
    let name = a.auth.share(who.admin, bot.clone(), name, level).await?;
    let what = match level {
        Some(Level::Owner) => format!("Gehört jetzt auch {name}"),
        Some(Level::Edit) => format!("Freigegeben für {name}: Verwalten"),
        Some(Level::View) => format!("Freigegeben für {name}: Ansehen"),
        None => format!("Freigabe für {name} beendet"),
    };
    a.auth.log(&who, &title, what).await;
    all_shares(&a, bot).await
}
