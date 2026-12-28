//! Anmeldung mit einem Discord-Konto und was Gaeste damit erreichen.

use std::sync::Arc;

use axum::{
    extract::{rejection::JsonRejection, Path, RawPathParams, Request, State},
    http::{header, HeaderMap, HeaderValue, Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    routing::{get, post},
    Extension, Json, RequestExt, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use serenity::all::UserId;

use super::{parse, sounds, Access, ApiError, ApiResult, Bots, Manager};
use crate::{
    auth::{Guest, NewApplication, Who, AWAY},
    discord::{presence::Presence, Rank},
    manager::BotView,
};

type Input<T> = Result<Json<T>, JsonRejection>;
type Shared = State<Arc<Access>>;

/// Mehr erreicht ein Gast nicht. Alles mit `{server}` nur fuer seine eigenen Server.
const ROUTES: [(&str, &[Method]); 10] = [
    ("/api/bots", &[Method::GET]),
    ("/api/logout", &[Method::POST]),
    ("/api/bots/{id}/servers/{server}/settings", &[Method::GET]),
    (
        "/api/bots/{id}/servers/{server}/settings/{module}",
        &[Method::PUT],
    ),
    ("/api/bots/{id}/servers/{server}/filters", &[Method::GET]),
    ("/api/bots/{id}/servers/{server}/feeds", &[Method::POST]),
    (
        "/api/bots/{id}/servers/{server}/feeds/{number}",
        &[Method::DELETE],
    ),
    (
        "/api/bots/{id}/servers/{server}/members/{user}",
        &[Method::GET, Method::DELETE],
    ),
    ("/api/bots/{id}/servers/{server}/actions", &[Method::GET]),
    (
        "/api/bots/{id}/servers/{server}/actions/{key}",
        &[Method::POST],
    ),
];
const MUSIC: &str = "/api/bots/{id}/servers/{server}/music";

/// Der Gast, fuer den der Arbeiter handelt: seine Nummer bei Discord.
#[derive(Clone, Copy)]
pub struct Acting(pub u64);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    code: String,
    state: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Open {
    open: bool,
}

pub fn routes(access: Arc<Access>) -> Router {
    Router::new()
        .route("/api/discord/start", post(start))
        .route("/api/discord/enter", post(enter))
        .route("/api/discord", get(show).put(save).delete(forget))
        .route("/api/bots/{id}/guests", get(shared).put(share))
        .with_state(access)
}

/// Schickt den Browser zu Discord. Das Cookie zeigt danach, dass es derselbe ist.
async fn start(State(a): Shared, headers: HeaderMap) -> ApiResult<Response> {
    let (verifier, url) = a.auth.begin_discord(&a.home(&headers)).await?;
    let mut res = Json(json!({ "url": url })).into_response();
    let line = a.cookie_line(&headers, a.way_name(&headers), &verifier, AWAY.as_secs());
    add_cookie(&mut res, line);
    Ok(res)
}

async fn enter(
    State(a): Shared,
    Extension(bots): Extension<Bots>,
    headers: HeaderMap,
    body: Input<Entry>,
) -> ApiResult<Response> {
    let Entry { code, state } = parse(body)?;
    let verifier = a.way(&headers).unwrap_or_default();
    let home = a.home(&headers);
    let visitor = a.auth.finish_discord(&verifier, &state, &code, &home);
    let visitor = visitor.await?;
    let open = a.auth.open_bots().await?;
    let all = bots.list().await.into_iter();
    let servers = all.filter(|bot| open.contains(&bot.id));
    let mut servers: Vec<_> = servers.flat_map(|bot| bot.servers).map(|s| s.id).collect();
    servers.retain(|id| visitor.manages.contains(id));
    servers.sort();
    servers.dedup();
    if servers.is_empty() {
        let text = "Du verwaltest keinen Server, den du hier einstellen kannst. Du brauchst dort das Recht „Server verwalten“, und der Besitzer des Bots muss die Anmeldung mit Discord für ihn freigeben.";
        return Err(ApiError::new(StatusCode::FORBIDDEN, text));
    }
    let token = a.auth.admit_guest(visitor, servers).await?;
    let mut res = StatusCode::NO_CONTENT.into_response();
    let age = crate::auth::GUEST.as_secs();
    add_cookie(
        &mut res,
        a.cookie_line(&headers, a.guest_name(&headers), &token, age),
    );
    // Jeder Versuch braucht einen neuen Weg ueber Discord.
    add_cookie(
        &mut res,
        a.cookie_line(&headers, a.way_name(&headers), "", 0),
    );
    Ok(res)
}

pub fn add_cookie(res: &mut Response, line: String) {
    if let Ok(line) = HeaderValue::try_from(line) {
        res.headers_mut().append(header::SET_COOKIE, line);
    }
}

async fn show(State(a): Shared, headers: HeaderMap) -> ApiResult<Json<Value>> {
    Ok(Json(json!({
        "application": a.auth.discord().await?,
        "redirect": a.home(&headers),
    })))
}

async fn save(
    State(a): Shared,
    Extension(who): Extension<Who>,
    body: Input<NewApplication>,
) -> ApiResult<StatusCode> {
    a.auth.set_discord(parse(body)?).await?;
    a.auth
        .log(&who, "", "Anmeldung mit Discord eingerichtet")
        .await;
    Ok(StatusCode::NO_CONTENT)
}

async fn forget(State(a): Shared, Extension(who): Extension<Who>) -> ApiResult<StatusCode> {
    a.auth.drop_discord().await?;
    a.auth
        .log(&who, "", "Anmeldung mit Discord ausgeschaltet")
        .await;
    Ok(StatusCode::NO_CONTENT)
}

async fn shared(State(a): Shared, Path(id): Path<String>) -> ApiResult<Json<Value>> {
    Ok(Json(json!({
        "open": a.auth.open_bots().await?.contains(&id),
        "possible": a.auth.discord().await?.is_some(),
    })))
}

async fn share(
    State(a): Shared,
    Extension(who): Extension<Who>,
    Extension(bots): Extension<Bots>,
    Path(id): Path<String>,
    body: Input<Open>,
) -> ApiResult<Json<Value>> {
    let Open { open } = parse(body)?;
    let name = bots.name(&id).await?;
    a.auth.open_bot(id.clone(), open).await?;
    let what = match open {
        true => "Für Serververwalter freigegeben",
        false => "Freigabe für Serververwalter beendet",
    };
    a.auth.log(&who, &name, what).await;
    shared(State(a), Path(id)).await
}

/// Der Gast hinter einer Anfrage, wenn er das Gewuenschte darf. `None`: Es ist keiner.
/// Ob er den Server noch verwaltet, fragt danach `check_rank` bei Discord.
pub async fn admit(a: &Access, req: &mut Request, route: Option<&str>) -> ApiResult<Option<Guest>> {
    let Some(token) = a.guest_token(req.headers()) else {
        return Ok(None);
    };
    let Some(mut guest) = a.auth.guest(token).await? else {
        return Ok(None);
    };
    let method = req.method().clone();
    let known = |route: &str| {
        let mut all = ROUTES.iter();
        all.any(|(own, methods)| *own == route && methods.contains(&method))
            || route == MUSIC && matches!(method, Method::GET | Method::POST)
    };
    let Some(route) = route.filter(|route| known(route)) else {
        let text = "Das geht nur mit einem eigenen Konto.";
        return Err(ApiError::new(StatusCode::FORBIDDEN, text));
    };
    if route.contains("{id}") {
        let (id, server) = place(req).await?;
        let open = a.auth.open_bots().await?.contains(&id);
        if !open || !guest.servers.contains(&server) {
            return Err(crate::manager::ManagerError::NotFound.into());
        }
        a.limit_guest(&guest, (route != MUSIC).then_some(&id))?;
    } else {
        a.limit_guest(&guest, None)?;
    }
    guest.source = a.source(req.headers());
    Ok(Some(guest))
}

/// Bot und Server, wie sie auch die Route sieht.
async fn place(req: &mut Request) -> ApiResult<(String, String)> {
    let params = req.extract_parts::<RawPathParams>().await.ok();
    let find = |name: &str| {
        let mut all = params.as_ref()?.iter();
        let (_, value) = all.find(|(key, _)| *key == name)?;
        Some(value.to_owned())
    };
    let found = find("id").zip(find("server"));
    found.ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "Ungültige Adresse."))
}

/// Fragt bei Discord, ob der Gast den Server jetzt gerade verwaltet. Wer das Recht verliert,
/// kommt spaetestens nach einer halben Minute nicht mehr heran.
pub async fn check_rank(
    State(m): State<Arc<Manager>>,
    mut req: Request,
    next: Next,
) -> ApiResult<Response> {
    let Some(Acting(user)) = req.extensions().get().copied() else {
        return Ok(next.run(req).await);
    };
    let (id, server) = place(&mut req).await?;
    let (bot, me, guild, _) = sounds::place(&m, &id, &server)?;
    let Some(token) = bot.token().filter(|_| user > 0) else {
        return Err(crate::manager::ManagerError::NotFound.into());
    };
    let http = m.http(&token);
    let found = Rank::fetch(&http, me, guild, UserId::new(user));
    let found = tokio::time::timeout(std::time::Duration::from_secs(15), found).await;
    let unavailable = |text: String| ApiError::new(StatusCode::BAD_GATEWAY, text);
    let rank = found
        .map_err(|_| unavailable("Discord antwortet gerade nicht.".into()))?
        .map_err(unavailable)?;
    let Some(rank) = rank else {
        let text = "Dir fehlt auf diesem Server das Recht „Server verwalten“.";
        return Err(ApiError::new(StatusCode::FORBIDDEN, text));
    };
    req.extensions_mut().insert(rank);
    Ok(next.run(req).await)
}

/// Was ein Gast von einem Bot sieht: nur, was er zum Einstellen braucht.
pub fn view(bot: BotView, guest: &Guest) -> BotView {
    let servers = bot.servers.into_iter();
    BotView {
        servers: servers.filter(|s| guest.servers.contains(&s.id)).collect(),
        rules: String::new(),
        error: None,
        guilds: None,
        application_id: None,
        presence: Presence::default(),
        pulse: None,
        ..bot
    }
}
