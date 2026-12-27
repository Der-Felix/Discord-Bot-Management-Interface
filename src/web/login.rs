//! Anmeldung und die Frage, wer das Dashboard benutzen darf.

use std::sync::Arc;

use axum::{
    extract::{rejection::JsonRejection, MatchedPath, RawPathParams, Request, State},
    http::{header, HeaderMap, HeaderValue, Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    routing::{get, post, put},
    Extension, Json, RequestExt, Router,
};
use serde::Deserialize;
use serde_json::json;

use super::{parse, ApiError, ApiResult, PORT};
use crate::auth::{self, Auth, Denied, Level, Who};

const HOSTS: [&str; 2] = ["127.0.0.1:9090", "localhost:9090"];
/// Ohne Anmeldung erreichbar. Alles andere ist gesperrt, auch was es nicht gibt.
const PUBLIC: [&str; 13] = [
    "/",
    "/app.css",
    "/app.js",
    "/theme.js",
    "/icon.svg",
    "/favicon.ico",
    "/touch-icon.png",
    "/inter.woff2",
    "/space-grotesk.woff2",
    "/api/session",
    "/api/setup",
    "/api/login",
    "/api/join",
];
/// Eigene Angelegenheiten, die jedes Konto selbst regelt.
const OWN: [&str; 5] = [
    "/api/bots",
    "/api/name",
    "/api/password",
    "/api/logout",
    "/api/logout-all",
];

pub struct Access {
    pub auth: Auth,
    /// Eigene Domain hinter einem Proxy mit HTTPS, z. B. `bots.example.org`.
    domain: Option<String>,
}

impl Access {
    /// `url` ist die Adresse von aussen, zum Beispiel `https://bots.example.org`.
    pub fn new(auth: Auth, url: Option<&str>) -> Result<Arc<Self>, String> {
        let domain = url.map(|url| domain("DISCORD_BMI_URL", url)).transpose()?;
        Ok(Arc::new(Self { auth, domain }))
    }

    /// `Some(true)`: ueber die eigene Domain, `Some(false)`: auf dem Geraet selbst.
    fn comes_from_outside(&self, headers: &HeaderMap) -> Option<bool> {
        let mut hosts = headers.get_all(header::HOST).iter();
        let (Some(host), None) = (hosts.next(), hosts.next()) else {
            return None;
        };
        let host = host.to_str().ok()?;
        self.place(host, headers)
    }

    fn place(&self, host: &str, headers: &HeaderMap) -> Option<bool> {
        if HOSTS.iter().any(|h| h.eq_ignore_ascii_case(host)) {
            // Ein Proxy, der fremde Anfragen als lokale ausgibt, waere ein Loch.
            let proxied = ["x-forwarded-for", "x-forwarded-host", "forwarded"];
            return (!proxied.iter().any(|h| headers.contains_key(*h))).then_some(false);
        }
        let own = self.domain.as_deref()?;
        own.eq_ignore_ascii_case(host).then_some(true)
    }

    fn is_own_origin(&self, origin: &str, outside: bool) -> bool {
        match (outside, &self.domain) {
            (true, Some(own)) => origin.eq_ignore_ascii_case(&format!("https://{own}")),
            _ => HOSTS
                .iter()
                .any(|h| origin.eq_ignore_ascii_case(&format!("http://{h}"))),
        }
    }

    /// Schuetzt vor DNS-Rebinding und CSRF. Liefert, ob die Anfrage von aussen kommt.
    pub fn check(
        &self,
        method: &Method,
        headers: &HeaderMap,
        authority: Option<&str>,
    ) -> ApiResult<bool> {
        let forbidden = |m| Err(ApiError::new(StatusCode::FORBIDDEN, m));
        let Some(outside) = self.comes_from_outside(headers) else {
            return forbidden("Ungültiger Host.");
        };
        if authority.is_some_and(|a| self.place(a, headers) != Some(outside)) {
            return forbidden("Ungültiger Host.");
        }
        if matches!(*method, Method::GET | Method::HEAD) {
            return Ok(outside);
        }
        let origin_ok = headers
            .get_all(header::ORIGIN)
            .iter()
            .all(|o| o.to_str().is_ok_and(|o| self.is_own_origin(o, outside)));
        let site_ok = headers
            .get_all("sec-fetch-site")
            .iter()
            .all(|s| s == "same-origin" || s == "none");
        if !origin_ok || !site_ok {
            return forbidden("Anfragen von anderen Seiten sind nicht erlaubt.");
        }
        Ok(outside)
    }

    /// Adresse zum Weitergeben. Ohne eigene Domain gilt sie nur auf dem Geraet selbst.
    pub fn link(&self, end: &str) -> serde_json::Value {
        let start = match &self.domain {
            Some(own) => format!("https://{own}"),
            None => format!("http://127.0.0.1:{PORT}"),
        };
        json!({ "link": format!("{start}/#{end}"), "local": self.domain.is_none() })
    }

    fn is_outside(&self, headers: &HeaderMap) -> bool {
        self.comes_from_outside(headers) != Some(false)
    }

    /// Der Proxy haengt die Adresse des Besuchers hinten an, alles davor kann erfunden sein.
    fn source(&self, headers: &HeaderMap) -> String {
        if !self.is_outside(headers) {
            return "diesem Gerät".into();
        }
        let last = headers.get_all("x-forwarded-for").iter().next_back();
        let last = last.and_then(|v| v.to_str().ok()?.rsplit(',').next());
        auth::source(last.unwrap_or(""))
    }

    fn cookie_name(&self, headers: &HeaderMap) -> &'static str {
        // Der Browser nimmt `__Host-` nur ueber HTTPS und nur fuer genau diese Domain an.
        match self.is_outside(headers) {
            true => "__Host-bmi_session",
            false => "bmi_session",
        }
    }

    fn token(&self, headers: &HeaderMap) -> Option<String> {
        let name = self.cookie_name(headers);
        let cookies = headers.get_all(header::COOKIE).iter();
        cookies
            .filter_map(|v| v.to_str().ok())
            .flat_map(|v| v.split(';'))
            .filter_map(|pair| pair.trim().split_once('='))
            .find(|(own, _)| *own == name)
            .map(|(_, token)| token.to_owned())
    }

    fn cookie(&self, headers: &HeaderMap, token: &str) -> Response {
        let age = match token {
            "" => 0,
            _ => auth::SESSION.as_secs(),
        };
        let secure = match self.is_outside(headers) {
            true => "; Secure",
            false => "",
        };
        let name = self.cookie_name(headers);
        let value =
            format!("{name}={token}; Path=/; Max-Age={age}; HttpOnly; SameSite=Strict{secure}");
        let mut res = StatusCode::NO_CONTENT.into_response();
        if let Ok(value) = HeaderValue::try_from(value) {
            res.headers_mut().insert(header::SET_COOKIE, value);
        }
        res
    }
}

/// Nur HTTPS: Sonst liest jeder auf dem Weg das Passwort mit. `name` steht im Fehler.
pub fn domain(name: &str, url: &str) -> Result<String, String> {
    let host = url.trim().strip_prefix("https://");
    let host = host.map(|h| h.trim_end_matches('/').to_ascii_lowercase());
    host.filter(|h| {
        let allowed = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b':');
        !h.is_empty() && h.bytes().all(allowed)
    })
    .ok_or_else(|| format!("{name} muss wie https://bots.example.org aussehen, nicht {url:?}"))
}

impl From<Denied> for ApiError {
    fn from(e: Denied) -> Self {
        match e {
            Denied::Invalid(m) => Self(StatusCode::BAD_REQUEST, m),
            Denied::Wrong => {
                Self::new(StatusCode::UNAUTHORIZED, "Name oder Passwort stimmt nicht.")
            }
            Denied::Missing => Self::new(StatusCode::NOT_FOUND, "Das gibt es nicht mehr."),
            Denied::Wait(seconds) => {
                let minutes = seconds.div_ceil(60);
                let text = format!("Zu viele Versuche. Warte etwa {minutes} Min.");
                Self(StatusCode::TOO_MANY_REQUESTS, text)
            }
            Denied::Failed => Self::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Die Anmeldung ist gerade nicht möglich. Näheres steht im Protokoll des Servers.",
            ),
        }
    }
}

pub fn routes(access: Arc<Access>) -> Router {
    Router::new()
        .route("/api/session", get(session))
        .route("/api/setup", post(set_up))
        .route("/api/login", post(sign_in))
        .route("/api/join", post(join))
        .route("/api/name", put(rename))
        .route("/api/logout", post(sign_out))
        .route("/api/logout-all", post(sign_out_everywhere))
        .route("/api/password", put(change))
        .with_state(access)
}

/// Laesst nur Konten durch, die das Gewuenschte duerfen.
pub async fn require(State(a): State<Arc<Access>>, mut req: Request, next: Next) -> Response {
    if PUBLIC.contains(&req.uri().path()) {
        return next.run(req).await;
    }
    match admit(&a, &mut req).await {
        Ok(who) => {
            req.extensions_mut().insert(who);
            next.run(req).await
        }
        Err(e) => e.into_response(),
    }
}

async fn admit(a: &Access, req: &mut Request) -> ApiResult<Who> {
    let route = req.extensions().get::<MatchedPath>().cloned();
    let route = route.as_ref().map(MatchedPath::as_str);
    let is_bot = route.is_some_and(|r| r.starts_with("/api/bots/{id}"));
    let bot = match is_bot {
        true => Some(bot_id(req).await?),
        false => None,
    };
    let found = match a.token(req.headers()) {
        Some(token) => a.auth.who(token, bot).await?,
        None => None,
    };
    let Some((who, level)) = found else {
        let text = "Bitte melde dich an.";
        return Err(ApiError::new(StatusCode::UNAUTHORIZED, text));
    };
    match route {
        Some(route) if is_bot => {
            // Wer nichts mit dem Bot zu tun hat, erfaehrt nicht einmal, dass es ihn gibt.
            let Some(level) = level else {
                return Err(crate::manager::ManagerError::NotFound.into());
            };
            if level < needed(req.method(), route) {
                let text = "Dafür fehlt dir das Recht. Frag den Besitzer des Bots.";
                return Err(ApiError::new(StatusCode::FORBIDDEN, text));
            }
        }
        // Alles, was nicht ausdruecklich fuer alle ist, bleibt den Admins.
        Some(route) if !who.admin && !OWN.contains(&route) => {
            let text = "Das können nur Admins.";
            return Err(ApiError::new(StatusCode::FORBIDDEN, text));
        }
        _ => {}
    }
    Ok(who)
}

/// Die ID, wie sie auch die Route sieht, also ohne Prozentzeichen.
async fn bot_id(req: &mut Request) -> ApiResult<String> {
    let params = req.extract_parts::<RawPathParams>().await.ok();
    let id = params
        .as_ref()
        .and_then(|p| p.iter().find(|(key, _)| *key == "id"));
    let id = id.map(|(_, value)| value.to_owned());
    id.ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "Ungültige Adresse."))
}

fn needed(method: &Method, route: &str) -> Level {
    let own = [
        "/api/bots/{id}/token",
        "/api/bots/{id}/ai-key",
        "/api/bots/{id}/rights",
        "/api/bots/{id}/uptime/public",
        "/api/bots/{id}/uptime/webhook",
    ];
    if own.contains(&route) || (method == Method::DELETE && route == "/api/bots/{id}") {
        return Level::Owner;
    }
    match *method {
        Method::GET | Method::HEAD => Level::View,
        _ => Level::Edit,
    }
}

// Absichtlich kein `Debug`: enthaelt Passwoerter im Klartext.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Login {
    name: String,
    password: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Join {
    token: String,
    /// Fehlt bei einem neuen Passwort fuer ein vorhandenes Konto.
    name: Option<String>,
    password: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Name {
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewPassword {
    old: String,
    new: String,
}

type Input<T> = Result<Json<T>, JsonRejection>;

async fn session(
    State(a): State<Arc<Access>>,
    headers: HeaderMap,
) -> ApiResult<Json<serde_json::Value>> {
    let found = match a.token(&headers) {
        Some(token) => a.auth.who(token, None).await?,
        None => None,
    };
    Ok(Json(match found {
        Some((who, _)) => json!({
            "signed_in": true,
            "name": who.name,
            "admin": who.admin,
            "bots": who.bots,
        }),
        None => json!({
            "signed_in": false,
            "accounts": a.auth.has_accounts().await?,
            "local": !a.is_outside(&headers),
        }),
    }))
}

async fn set_up(
    State(a): State<Arc<Access>>,
    headers: HeaderMap,
    body: Input<Login>,
) -> ApiResult<Response> {
    let Login { name, password } = parse(body)?;
    // Sonst koennte ein Fremder schneller sein.
    if a.is_outside(&headers) {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "Das erste Konto legst du über den SSH-Tunnel an, nicht über die Domain.",
        ));
    }
    let token = a.auth.set_up(name, password).await?;
    Ok(a.cookie(&headers, &token))
}

async fn sign_in(
    State(a): State<Arc<Access>>,
    headers: HeaderMap,
    body: Input<Login>,
) -> ApiResult<Response> {
    let Login { name, password } = parse(body)?;
    let token = a.auth.sign_in(&a.source(&headers), name, password).await?;
    Ok(a.cookie(&headers, &token))
}

async fn join(
    State(a): State<Arc<Access>>,
    headers: HeaderMap,
    body: Input<Join>,
) -> ApiResult<Response> {
    let Join {
        token,
        name,
        password,
    } = parse(body)?;
    let is_new = name.is_some();
    let (token, name) = a.auth.join(token, name, password).await?;
    let what = match is_new {
        true => "Konto angelegt",
        false => "Neues Passwort festgelegt",
    };
    a.auth.record(&name, "", what).await;
    Ok(a.cookie(&headers, &token))
}

async fn rename(
    State(a): State<Arc<Access>>,
    Extension(who): Extension<Who>,
    body: Input<Name>,
) -> ApiResult<StatusCode> {
    let name = a.auth.rename(who.id, parse(body)?.name).await?;
    let what = format!("Konto umbenannt in {name}");
    a.auth.record(&who.name, "", what).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn change(
    State(a): State<Arc<Access>>,
    Extension(who): Extension<Who>,
    headers: HeaderMap,
    body: Input<NewPassword>,
) -> ApiResult<Response> {
    let NewPassword { old, new } = parse(body)?;
    let source = a.source(&headers);
    let token = match a.auth.change_password(&source, who.id, old, new).await {
        // 401 hieße „nicht angemeldet“.
        Err(Denied::Wrong) => {
            let text = "Das bisherige Passwort stimmt nicht.";
            return Err(ApiError::new(StatusCode::BAD_REQUEST, text));
        }
        other => other?,
    };
    Ok(a.cookie(&headers, &token))
}

async fn sign_out(State(a): State<Arc<Access>>, headers: HeaderMap) -> ApiResult<Response> {
    if let Some(token) = a.token(&headers) {
        a.auth.sign_out(token).await?;
    }
    Ok(a.cookie(&headers, ""))
}

async fn sign_out_everywhere(
    State(a): State<Arc<Access>>,
    Extension(who): Extension<Who>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    a.auth.sign_out_everywhere(who.id).await?;
    Ok(a.cookie(&headers, ""))
}
