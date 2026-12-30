//! Was jedes Konto selbst regelt: Passkeys, Geraete, E-Mail und das erneute Bestaetigen.

use std::sync::Arc;

use axum::{
    extract::{rejection::JsonRejection, DefaultBodyLimit, Path, State},
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::{delete, get, post, put},
    Extension, Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};

use super::{login::wrong_password, logins, parse, Access, ApiError, ApiResult};
use crate::auth::{
    passkey::{NewPasskey, Passkey, Proof},
    tastes, Contact, Notice, Seat, Who,
};
use crate::system;

type Input<T> = Result<Json<T>, JsonRejection>;
type Shared = State<Arc<Access>>;
type Me = Extension<Who>;

// Absichtlich kein `Debug`: enthaelt ein Passwort im Klartext.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Confirm {
    password: String,
    /// Fehlt, bis der Server danach fragt.
    code: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Forgot {
    /// Name oder E-Mail-Adresse.
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Mail {
    mail: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Token {
    token: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Alerts {
    on: bool,
}

pub fn routes(access: Arc<Access>) -> Router {
    Router::new()
        .route("/api/me", get(about).delete(remove))
        .route("/api/passkey/start", post(ask))
        .route("/api/passkey/enter", post(enter))
        .route("/api/forgot", post(forgot))
        .route("/api/confirm", post(confirm))
        .route(
            "/api/confirm/passkey",
            get(ask_again).post(confirm_with_passkey),
        )
        .route("/api/passkeys", get(passkeys).post(add_passkey))
        .route("/api/passkeys/new", get(begin_passkey))
        .route("/api/passkeys/{key}", delete(remove_passkey))
        .route("/api/tastes", get(tastes))
        .route(
            "/api/tastes/{key}",
            put(set_taste).layer(DefaultBodyLimit::max(tastes::MAX)),
        )
        .route("/api/system", get(system))
        .route("/api/seats", get(seats))
        .route("/api/seats/{seat}", delete(end_seat))
        .route(
            "/api/contact",
            get(contact).put(set_address).delete(drop_address),
        )
        .route("/api/contact/confirm", post(confirm_address))
        .route("/api/contact/alerts", put(set_alerts))
        .with_state(access)
}

async fn about(State(a): Shared, Extension(who): Me) -> ApiResult<Json<Value>> {
    let mut about = a.auth.about(who.id.clone()).await?;
    about["youtube_anmeldungen"] = logins::about(who.id).await?;
    Ok(Json(about))
}

async fn remove(State(a): Shared, Extension(who): Me) -> ApiResult<StatusCode> {
    a.auth.leave(&who).await?;
    logins::forget_account(who.id).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn ask(State(a): Shared, headers: HeaderMap) -> ApiResult<Json<Value>> {
    Ok(Json(a.auth.ask_for_passkey(None, &a.site(&headers)?)?))
}

async fn enter(State(a): Shared, headers: HeaderMap, body: Input<Proof>) -> ApiResult<Response> {
    let site = a.site(&headers)?;
    let token = a.auth.enter_with_passkey(&site, parse(body)?).await?;
    Ok(a.welcome(&headers, &token).await)
}

/// Antwortet immer gleich und gleich schnell. Ob es das Konto gibt, erfaehrt nur, wer das
/// Postfach lesen kann.
async fn forgot(
    State(a): Shared,
    headers: HeaderMap,
    body: Input<Forgot>,
) -> ApiResult<StatusCode> {
    let name = parse(body)?.name;
    a.auth.may_ask_for_link(&a.source(&headers))?;
    tokio::spawn(async move {
        // Der Grund steht schon im Protokoll.
        let _ = a.auth.forgot(name).await;
    });
    Ok(StatusCode::ACCEPTED)
}

async fn confirm(
    State(a): Shared,
    Extension(who): Me,
    headers: HeaderMap,
    body: Input<Confirm>,
) -> ApiResult<StatusCode> {
    let Confirm { password, code } = parse(body)?;
    let source = a.source(&headers);
    match a.auth.prove(&source, who, password, code).await {
        Err(crate::auth::Denied::Second) => Ok(StatusCode::ACCEPTED),
        other => {
            other.map_err(wrong_password)?;
            Ok(StatusCode::NO_CONTENT)
        }
    }
}

async fn ask_again(
    State(a): Shared,
    Extension(who): Me,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let site = a.site(&headers)?;
    Ok(Json(a.auth.ask_for_passkey(Some(&who), &site)?))
}

async fn confirm_with_passkey(
    State(a): Shared,
    Extension(who): Me,
    headers: HeaderMap,
    body: Input<Proof>,
) -> ApiResult<StatusCode> {
    let site = a.site(&headers)?;
    a.auth.prove_with_passkey(&who, &site, parse(body)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn passkeys(State(a): Shared, Extension(who): Me) -> ApiResult<Json<Vec<Passkey>>> {
    Ok(Json(a.auth.passkeys(who.id).await?))
}

async fn begin_passkey(
    State(a): Shared,
    Extension(who): Me,
    headers: HeaderMap,
) -> ApiResult<Json<Value>> {
    let site = a.site(&headers)?;
    Ok(Json(a.auth.begin_passkey(&who, &site).await?))
}

async fn add_passkey(
    State(a): Shared,
    Extension(who): Me,
    headers: HeaderMap,
    body: Input<NewPasskey>,
) -> ApiResult<Json<Value>> {
    let new = parse(body)?;
    let name = new.name.trim().to_owned();
    let spares = a.auth.add_passkey(&who, &a.site(&headers)?, new).await?;
    a.auth
        .log(&who, "", format!("Passkey „{name}“ angelegt"))
        .await;
    a.auth.notify(&who.id, Notice::Passkey(name, true)).await;
    Ok(Json(json!({ "spares": spares })))
}

async fn remove_passkey(
    State(a): Shared,
    Extension(who): Me,
    Path(key): Path<String>,
) -> ApiResult<StatusCode> {
    let name = a.auth.remove_passkey(who.id.clone(), key).await?;
    a.auth
        .log(&who, "", format!("Passkey „{name}“ entfernt"))
        .await;
    a.auth.notify(&who.id, Notice::Passkey(name, false)).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn tastes(State(a): Shared, Extension(who): Me) -> ApiResult<Json<Value>> {
    Ok(Json(a.auth.tastes(who.id).await?.into()))
}

async fn set_taste(
    State(a): Shared,
    Extension(who): Me,
    Path(key): Path<String>,
    body: Input<Value>,
) -> ApiResult<Json<Value>> {
    Ok(Json(a.auth.set_taste(who.id, &key, parse(body)?).await?))
}

/// Wie ausgelastet der Server ist. Ob das alle angeht, entscheidet ein Admin.
async fn system(State(a): Shared, Extension(who): Me) -> ApiResult<Json<system::Load>> {
    if !who.admin && !a.auth.limits().await?.load {
        let text = "Die Auslastung des Servers sehen nur Admins.";
        return Err(ApiError::new(StatusCode::FORBIDDEN, text));
    }
    let text = "Die Auslastung wird gerade nicht gemessen.";
    let load = system::load();
    let load = load.ok_or_else(|| ApiError::new(StatusCode::SERVICE_UNAVAILABLE, text))?;
    Ok(Json(load))
}

async fn seats(State(a): Shared, Extension(who): Me) -> ApiResult<Json<Vec<Seat>>> {
    Ok(Json(a.auth.seats(&who).await?))
}

async fn end_seat(
    State(a): Shared,
    Extension(who): Me,
    Path(seat): Path<String>,
) -> ApiResult<StatusCode> {
    a.auth.end_session(who.id, seat).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn contact(State(a): Shared, Extension(who): Me) -> ApiResult<Json<Contact>> {
    Ok(Json(a.auth.contact(who.id).await?))
}

async fn set_address(
    State(a): Shared,
    Extension(who): Me,
    body: Input<Mail>,
) -> ApiResult<StatusCode> {
    a.auth.begin_address(&who, &parse(body)?.mail).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn drop_address(State(a): Shared, Extension(who): Me) -> ApiResult<StatusCode> {
    a.auth.drop_address(who.id.clone()).await?;
    a.auth.log(&who, "", "E-Mail-Adresse entfernt").await;
    Ok(StatusCode::NO_CONTENT)
}

async fn confirm_address(
    State(a): Shared,
    Extension(who): Me,
    body: Input<Token>,
) -> ApiResult<StatusCode> {
    a.auth
        .confirm_address(who.id.clone(), parse(body)?.token)
        .await?;
    a.auth.log(&who, "", "E-Mail-Adresse bestätigt").await;
    Ok(StatusCode::NO_CONTENT)
}

async fn set_alerts(
    State(a): Shared,
    Extension(who): Me,
    body: Input<Alerts>,
) -> ApiResult<StatusCode> {
    a.auth.set_alerts(who.id, parse(body)?.on).await?;
    Ok(StatusCode::NO_CONTENT)
}
