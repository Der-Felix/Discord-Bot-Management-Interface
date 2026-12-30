//! Anmeldung und die Frage, wer das Dashboard benutzen darf.

use std::sync::{Arc, OnceLock, RwLock};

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

use super::{
    front::{self, Front},
    guests,
    limit::Limits,
    parse, ApiError, ApiResult, PORT,
};
use crate::{
    auth::{
        self,
        passkey::Site,
        second::{Second, Setup},
        Auth, Denied, Guest, Level, Notice, Who,
    },
    door::Door,
    legal::{self, Texts},
    metrics::Metrics,
    offsite::Offsite,
    release::{self, News},
};

const HOSTS: [&str; 2] = ["127.0.0.1:9090", "localhost:9090"];
/// Ohne Anmeldung erreichbar. Alles andere ist gesperrt, auch was es nicht gibt.
const PUBLIC: &[&str] = &[
    "/",
    front::ENTER,
    // Beides antwortet nur, solange die Startseite die Bots zeigt, oder ist fuer alle gleich.
    "/status.json",
    "/status.js",
    "/status.css",
    "/icon.svg",
    "/favicon.ico",
    "/touch-icon.png",
    "/app.webmanifest",
    "/app-192.png",
    "/app-512.png",
    "/app-mask.png",
    "/inter.woff2",
    "/space-grotesk.woff2",
    legal::IMPRINT,
    legal::PRIVACY,
    "/api/session",
    "/api/setup",
    "/api/login",
    "/api/join",
    "/api/forgot",
    "/api/passkey/start",
    "/api/passkey/enter",
    "/api/discord/start",
    "/api/discord/enter",
    // Prueft einen eigenen Schluessel.
    "/api/monitoring/checkmk",
];
fn public_path(path: &str) -> bool {
    PUBLIC.contains(&path) || super::DASHBOARD_FILES.iter().any(|(file, _)| *file == path)
}

/// Eigene Angelegenheiten, die jedes Konto selbst regelt.
const OWN: [&str; 34] = [
    "/api/bots",
    // Welche Bots das Konto ändern darf, prüft der Weg für jeden einzeln.
    "/api/configs/preview",
    "/api/configs/apply",
    // Nur von Bots, deren Protokoll dieses Konto lesen darf.
    "/api/trouble",
    "/api/activity",
    // Nur von Bots, die dieses Konto sieht.
    "/api/metrics/{span}",
    "/api/tastes",
    "/api/tastes/{key}",
    // Nur, was Besucher ohnehin sehen.
    "/api/outside",
    "/api/outside/feeds/{feed}",
    // Wer das sehen darf, prueft der Weg selbst.
    "/api/system",
    "/api/version",
    "/api/me",
    "/api/name",
    "/api/password",
    "/api/logout",
    "/api/logout-all",
    "/api/second",
    "/api/second/off",
    "/api/second/spares",
    "/api/confirm",
    "/api/confirm/passkey",
    "/api/passkeys",
    "/api/passkeys/new",
    "/api/passkeys/{key}",
    "/api/seats",
    "/api/seats/{seat}",
    "/api/contact",
    "/api/contact/confirm",
    "/api/contact/alerts",
    // Nur eigene. Welchem Bot sie jemand zuweisen darf, prüft der Weg selbst.
    "/api/logins",
    "/api/logins/{login}",
    "/api/logins/{login}/test",
    "/api/logins/{login}/places",
];
/// Was auch jemand darf, der nur Benutzer verwaltet. Wie viel, prueft `auth`.
const USERS: [(&str, &[Method]); 5] = [
    ("/api/users", &[Method::GET]),
    ("/api/users/{account}", &[Method::PUT]),
    ("/api/groups", &[Method::GET]),
    ("/api/invites", &[Method::POST]),
    ("/api/invites/{invite}", &[Method::DELETE]),
];
/// Davor muss sich das Geraet vor Kurzem ausgewiesen haben.
const DELICATE: [&str; 16] = [
    "/api/me",
    "/api/front",
    "/api/door",
    "/api/legal",
    "/api/offsite",
    "/api/discord",
    "/api/users",
    "/api/groups",
    "/api/invites",
    "/api/limits",
    "/api/mailer",
    "/api/watchers",
    "/api/passkeys",
    "/api/contact",
    "/api/name",
    "/api/logins",
];
/// Erreichbar, solange ein Konto den zweiten Faktor erst noch einrichten muss.
const FIRST: [&str; 8] = [
    "/api/me",
    "/api/second",
    "/api/logout",
    "/api/logout-all",
    "/api/confirm",
    "/api/confirm/passkey",
    "/api/passkeys",
    "/api/passkeys/new",
];

/// Erreichbar, solange ein Konto erst ein laengeres Passwort festlegen muss.
const LONGER: [&str; 5] = [
    "/api/password",
    "/api/me",
    "/api/tastes",
    "/api/logout",
    "/api/logout-all",
];

/// So viele Anfragen aller Gaeste eines Bots in der Minute fragen bei Discord nach.
const MAX_GUESTS: u32 = 300;
/// Und so viele ein einzelner Gast, mit und ohne Nachfrage bei Discord.
const MAX_ASKS: u32 = 30;
const MAX_CALLS: u32 = 300;
const TEXTS: &str = "legal";
const FRONT: &str = "front";

pub struct Access {
    pub auth: Arc<Auth>,
    /// Fehlt in Tests, dort gibt es keine Datei.
    pub offsite: OnceLock<Arc<Offsite>>,
    /// Fragt nicht bei jedem Besuch der oeffentlichen Seiten die Datenbank.
    texts: tokio::sync::RwLock<Option<Arc<Texts>>>,
    front: tokio::sync::RwLock<Option<Front>>,
    /// Eigene Domain hinter einem Proxy mit HTTPS, z. B. `bots.example.org`.
    domain: RwLock<Option<String>>,
    /// Zugang ueber HTTPS ohne Proxy davor. Fehlt in Tests.
    pub door: OnceLock<Arc<Door>>,
    /// Neue Fassungen des Programms. Fehlt in Tests.
    pub news: OnceLock<Arc<News>>,
    /// Verlauf der Messwerte. Fehlt in den meisten Tests.
    pub metrics: OnceLock<Arc<Metrics>>,
    pub(super) limits: Limits,
}

impl Access {
    /// `url` ist die Adresse von aussen, zum Beispiel `https://bots.example.org`.
    pub fn new(auth: Auth, url: Option<&str>) -> Result<Arc<Self>, String> {
        let domain = url.map(|url| domain("DISCORD_BMI_URL", url)).transpose()?;
        let access = Arc::new(Self {
            auth: Arc::new(auth),
            offsite: OnceLock::new(),
            texts: Default::default(),
            front: Default::default(),
            domain: RwLock::default(),
            door: OnceLock::new(),
            news: OnceLock::new(),
            metrics: OnceLock::new(),
            limits: Limits::default(),
        });
        access.move_to(domain);
        Ok(access)
    }

    /// Ab jetzt gilt diese Domain. `None`: nur noch auf dem Geraet selbst.
    pub fn move_to(&self, domain: Option<String>) {
        let home = domain.as_ref().map(|domain| format!("https://{domain}"));
        self.auth.open_to_outside(home);
        *self.domain.write().unwrap_or_else(|e| e.into_inner()) = domain;
    }

    pub fn own(&self) -> Option<String> {
        let own = self.domain.read().unwrap_or_else(|e| e.into_inner());
        own.clone()
    }

    /// Impressum und Datenschutzerklaerung.
    pub async fn texts(&self) -> ApiResult<Arc<Texts>> {
        if let Some(texts) = &*self.texts.read().await {
            return Ok(texts.clone());
        }
        let mut kept = self.texts.write().await;
        let found = self.auth.setting(TEXTS).await?.unwrap_or_default();
        Ok(kept.insert(Arc::new(found)).clone())
    }

    pub async fn set_texts(&self, new: Texts) -> ApiResult<()> {
        let mut kept = self.texts.write().await;
        self.auth.set_setting(TEXTS, Some(&new)).await?;
        *kept = Some(Arc::new(new));
        Ok(())
    }

    /// Was Besucher ohne Anmeldung zuerst sehen.
    pub async fn front(&self) -> ApiResult<Front> {
        if let Some(front) = *self.front.read().await {
            return Ok(front);
        }
        let mut kept = self.front.write().await;
        let found = self.auth.setting(FRONT).await?.unwrap_or_default();
        Ok(*kept.insert(found))
    }

    pub async fn set_front(&self, new: Front) -> ApiResult<()> {
        let mut kept = self.front.write().await;
        self.auth.set_setting(FRONT, Some(&new)).await?;
        *kept = Some(new);
        Ok(())
    }

    /// Ob dieses Geraet angemeldet ist, als Konto oder als Gast.
    pub async fn is_known(&self, headers: &HeaderMap) -> ApiResult<bool> {
        if let Some(token) = self.token(headers) {
            if self.auth.who(token, None).await?.is_some() {
                return Ok(true);
            }
        }
        Ok(match self.guest_token(headers) {
            Some(token) => self.auth.guest(token).await?.is_some(),
            None => false,
        })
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
        let own = self.domain.read().unwrap_or_else(|e| e.into_inner());
        own.as_deref()?.eq_ignore_ascii_case(host).then_some(true)
    }

    fn is_own_origin(&self, origin: &str, outside: bool) -> bool {
        match (outside, self.own()) {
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
        let own = self.own();
        let start = match &own {
            Some(own) => format!("https://{own}"),
            None => format!("http://127.0.0.1:{PORT}"),
        };
        json!({ "link": format!("{start}/#{end}"), "local": own.is_none() })
    }

    fn is_outside(&self, headers: &HeaderMap) -> bool {
        self.comes_from_outside(headers) != Some(false)
    }

    /// Bremst zu viele Anfragen von einer Adresse, bevor sie Arbeit machen.
    pub fn limit(&self, req: &Request) -> ApiResult<()> {
        if !self.is_outside(req.headers()) {
            return Ok(());
        }
        let path = req.uri().path();
        let costly = req.method() != Method::GET && public_path(path);
        match self.limits.allow(&self.source(req.headers()), costly) {
            true => Ok(()),
            false => {
                let text = "Zu viele Anfragen. Warte eine Minute.";
                Err(ApiError::new(StatusCode::TOO_MANY_REQUESTS, text))
            }
        }
    }

    /// Fuer welche Adresse Passkeys gelten. Browser erlauben sie nicht fuer Zahlen.
    pub fn site(&self, headers: &HeaderMap) -> ApiResult<Site> {
        if let (true, Some(domain)) = (self.is_outside(headers), self.own()) {
            let id = domain.split(':').next().unwrap_or_default().to_owned();
            return Ok(Site {
                id,
                origin: format!("https://{domain}"),
            });
        }
        let name = format!("localhost:{PORT}");
        let host = headers.get(header::HOST);
        if host.is_some_and(|h| h.as_bytes().eq_ignore_ascii_case(name.as_bytes())) {
            return Ok(Site {
                id: "localhost".into(),
                origin: format!("http://{name}"),
            });
        }
        let text = format!("Passkeys gehen hier nur, wenn du http://{name} öffnest.");
        Err(ApiError::new(StatusCode::BAD_REQUEST, text))
    }

    /// Der Proxy haengt die Adresse des Besuchers hinten an, alles davor kann erfunden sein.
    fn visitor<'a>(&self, headers: &'a HeaderMap) -> &'a str {
        let last = headers.get_all("x-forwarded-for").iter().next_back();
        let last = last.and_then(|v| v.to_str().ok()?.rsplit(',').next());
        last.unwrap_or("")
    }

    pub fn source(&self, headers: &HeaderMap) -> String {
        match self.is_outside(headers) {
            true => auth::source(self.visitor(headers)),
            false => auth::HERE.into(),
        }
    }

    /// Die genaue Adresse. Nur fuer die Liste der eigenen Geraete, nie fuer den Verlauf.
    /// Lokal gibt es nur eine, der Server hoert auf keine andere.
    fn address(&self, headers: &HeaderMap) -> String {
        match self.is_outside(headers) {
            true => auth::address(self.visitor(headers)).unwrap_or_default(),
            false => "127.0.0.1".into(),
        }
    }

    /// Adressen, unter denen das Dashboard erreichbar ist.
    pub fn origins(&self) -> Vec<String> {
        let own = self.own().into_iter().map(|own| format!("https://{own}"));
        let local = HOSTS.iter().map(|host| format!("http://{host}"));
        own.chain(local).collect()
    }

    fn cookie_name(&self, headers: &HeaderMap) -> &'static str {
        // Der Browser nimmt `__Host-` nur ueber HTTPS und nur fuer genau diese Domain an.
        match self.is_outside(headers) {
            true => "__Host-bmi_session",
            false => "bmi_session",
        }
    }

    pub fn token(&self, headers: &HeaderMap) -> Option<String> {
        read_cookie(headers, self.cookie_name(headers))
    }

    pub fn guest_token(&self, headers: &HeaderMap) -> Option<String> {
        read_cookie(headers, self.guest_name(headers))
    }

    pub fn guest_name(&self, headers: &HeaderMap) -> &'static str {
        match self.is_outside(headers) {
            true => "__Host-bmi_guest",
            false => "bmi_guest",
        }
    }

    /// Zeigt nach dem Umweg ueber Discord, dass es derselbe Browser ist.
    pub fn way(&self, headers: &HeaderMap) -> Option<String> {
        read_cookie(headers, self.way_name(headers))
    }

    pub fn way_name(&self, headers: &HeaderMap) -> &'static str {
        match self.is_outside(headers) {
            true => "__Host-bmi_way",
            false => "bmi_way",
        }
    }

    /// Hierhin schickt Discord den Browser zurueck. `check` hat den Host schon geprueft.
    pub fn home(&self, headers: &HeaderMap) -> String {
        if let (true, Some(domain)) = (self.is_outside(headers), self.own()) {
            return format!("https://{domain}/");
        }
        let host = headers.get(header::HOST).and_then(|h| h.to_str().ok());
        let known = HOSTS
            .iter()
            .find(|own| host.is_some_and(|h| own.eq_ignore_ascii_case(h)));
        format!("http://{}/", known.unwrap_or(&HOSTS[0]))
    }

    /// Ein Gast bekommt nicht mehr, wenn er von vielen Adressen kommt. `asked` ist der Bot,
    /// wenn die Anfrage bei Discord nachfragt: Dort zaehlt jede fuer ihn, und zu viele
    /// wuerden alle Bots auf diesem Geraet aussperren.
    pub fn limit_guest(&self, guest: &Guest, asked: Option<&str>) -> ApiResult<()> {
        let user = guest.user;
        let few = |name: String, most| self.limits.allow_up_to(&name, most);
        let asks = asked.is_none_or(|bot| {
            few(format!("discord-ask {user}"), MAX_ASKS)
                && few(format!("discord-bot {bot}"), MAX_GUESTS)
        });
        match few(format!("discord {user}"), MAX_CALLS) && asks {
            true => Ok(()),
            false => {
                let text = "Zu viele Anfragen. Warte eine Minute.";
                Err(ApiError::new(StatusCode::TOO_MANY_REQUESTS, text))
            }
        }
    }

    /// Woran der Server einen Browser wiedererkennt.
    fn mark(&self, headers: &HeaderMap) -> Option<String> {
        let mark = read_cookie(headers, self.mark_name(headers));
        let is_mark = |v: &String| v.len() == 64 && v.bytes().all(|b| b.is_ascii_hexdigit());
        mark.filter(is_mark)
    }

    fn mark_name(&self, headers: &HeaderMap) -> &'static str {
        match self.is_outside(headers) {
            true => "__Host-bmi_device",
            false => "bmi_device",
        }
    }
}

fn read_cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    let cookies = headers.get_all(header::COOKIE).iter();
    cookies
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(own, _)| *own == name)
        .map(|(_, token)| token.to_owned())
}

impl Access {
    /// Begruesst ein frisch angemeldetes Geraet und warnt, wenn es neu ist.
    pub async fn welcome(&self, headers: &HeaderMap, token: &str) -> Response {
        let agent = headers.get(header::USER_AGENT);
        let agent = agent.and_then(|v| v.to_str().ok()).unwrap_or("");
        let source = self.source(headers);
        let new = || auth::random().unwrap_or_default();
        let mark = self.mark(headers).unwrap_or_else(new);
        let place = (&*source, &*self.address(headers));
        let new = self.auth.describe(token.to_owned(), agent, place, &mark);
        let new = new.await;
        if let Some(device) = new {
            if let Ok(Some((who, _))) = self.auth.who(token.to_owned(), None).await {
                let what = format!("Neues Gerät angemeldet: {device}");
                self.auth.record(&who.name, "", what, &source).await;
                let notice = Notice::Device(device, source);
                self.auth.notify(&who.id, notice).await;
            }
        }
        let mut res = self.cookie(headers, token);
        let mark = self.cookie_line(headers, self.mark_name(headers), &mark, auth::KNOWN as u64);
        if let Ok(mark) = HeaderValue::try_from(mark) {
            res.headers_mut().append(header::SET_COOKIE, mark);
        }
        res
    }

    pub fn cookie_line(&self, headers: &HeaderMap, name: &str, value: &str, age: u64) -> String {
        let secure = match self.is_outside(headers) {
            true => "; Secure",
            false => "",
        };
        format!("{name}={value}; Path=/; Max-Age={age}; HttpOnly; SameSite=Strict{secure}")
    }

    pub fn cookie(&self, headers: &HeaderMap, token: &str) -> Response {
        let age = match token {
            "" => 0,
            _ => auth::SESSION.as_secs(),
        };
        let value = self.cookie_line(headers, self.cookie_name(headers), token, age);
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
            Denied::Second => Self::new(StatusCode::FORBIDDEN, "Gib den Code aus deiner App ein."),
            Denied::Code => Self::new(
                StatusCode::BAD_REQUEST,
                "Der Code stimmt nicht. Jeder gilt nur einmal. Warte auf den nächsten und prüfe, ob die Uhr deines Handys richtig geht.",
            ),
            Denied::Blocked => Self::new(
                StatusCode::FORBIDDEN,
                "Dieses Konto ist gesperrt oder abgelaufen. Frag einen Admin.",
            ),
            Denied::Forbidden(m) => Self::new(StatusCode::FORBIDDEN, m),
            Denied::Unavailable(m) => Self::new(StatusCode::BAD_GATEWAY, m),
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
        .route(
            "/api/second",
            get(second).post(begin_second).put(confirm_second),
        )
        .route("/api/second/off", post(stop_second))
        .route("/api/second/spares", post(renew_spares))
        .with_state(access)
}

/// Laesst nur Konten durch, die das Gewuenschte duerfen.
pub async fn require(State(a): State<Arc<Access>>, mut req: Request, next: Next) -> Response {
    let path = req.uri().path();
    if public_path(path) || front::is_open(path) {
        return next.run(req).await;
    }
    if !path.starts_with("/api/") {
        return ApiError::new(StatusCode::NOT_FOUND, "Diese Seite gibt es nicht.").into_response();
    }
    match admit(&a, &mut req).await {
        Ok(mut who) => {
            who.source = a.source(req.headers());
            let address = a.address(req.headers());
            if !address.is_empty() && who.latest != address {
                // Nur zum Anzeigen, die Anfrage selbst haengt nicht daran.
                let _ = a.auth.moved(who.session.clone(), address.clone()).await;
                who.latest = address;
            }
            req.extensions_mut().insert(who);
            next.run(req).await
        }
        // Kein Konto angemeldet, vielleicht ein Gast.
        Err(e) if e.0 == StatusCode::UNAUTHORIZED => {
            let route = req.extensions().get::<MatchedPath>().cloned();
            let route = route.as_ref().map(MatchedPath::as_str);
            match guests::admit(&a, &mut req, route).await {
                Ok(Some(guest)) => {
                    req.extensions_mut().insert(guests::Acting(guest.user));
                    req.extensions_mut().insert(guest);
                    next.run(req).await
                }
                Ok(None) => e.into_response(),
                Err(e) => e.into_response(),
            }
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
    if who.must && !route.is_some_and(|r| FIRST.contains(&r)) {
        let text = "Richte zuerst einen Passkey oder die Zwei-Faktor-Anmeldung ein.";
        return Err(ApiError::new(StatusCode::FORBIDDEN, text));
    }
    if who.short && !who.must && !route.is_some_and(|r| LONGER.contains(&r)) {
        let text = "Lege zuerst ein längeres Passwort fest. So verlangen es die Regeln hier.";
        return Err(ApiError::new(StatusCode::FORBIDDEN, text));
    }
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
        Some(route) if !may_use(&who, req.method(), route) => {
            let text = "Das können nur Admins.";
            return Err(ApiError::new(StatusCode::FORBIDDEN, text));
        }
        _ => {}
    }
    let delicate = route.is_some_and(|route| is_delicate(req.method(), route));
    if delicate && !who.is_proven() {
        // Daran erkennt die Seite, dass sie nachfragen und es noch einmal versuchen soll.
        let text = "Bestätige zuerst, dass du es bist.";
        return Err(ApiError::new(StatusCode::PRECONDITION_REQUIRED, text));
    }
    Ok(who)
}

fn may_use(who: &Who, method: &Method, route: &str) -> bool {
    who.admin
        || OWN.contains(&route)
        || who.history && route == "/api/history"
        || who.users
            && USERS
                .iter()
                .any(|(own, methods)| *own == route && methods.contains(method))
}

/// Wer nur kurz an ein fremdes, angemeldetes Geraet kommt, soll damit keine Konten,
/// Rechte oder Zugaenge aendern koennen.
fn is_delicate(method: &Method, route: &str) -> bool {
    // Schon vor dem Anlegen, sonst bliebe auf dem Geraet ein Passkey ohne Konto liegen.
    if route == "/api/passkeys/new" {
        return true;
    }
    // Eine Prüfung ändert nichts und verrät nur, ob die eigene Anmeldung noch gilt.
    if matches!(*method, Method::GET | Method::HEAD) || route == "/api/logins/{login}/test" {
        return false;
    }
    let below = |start: &&str| {
        let end = route.strip_prefix(*start);
        end.is_some_and(|end| end.is_empty() || end.starts_with('/'))
    };
    route.ends_with("/music/cookies")
        || DELICATE.iter().any(below)
        || ["/rights", "/guests", "/token", "/ai-key", "/uptime/webhook"]
            .iter()
            .any(|end| route.strip_prefix("/api/bots/{id}") == Some(end))
        || route == "/api/bots/{id}" && *method == Method::DELETE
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
        "/api/bots/{id}/guests",
        "/api/bots/{id}/uptime/public",
        "/api/bots/{id}/uptime/webhook",
    ];
    // Links geben Fremden Zugang zur Musik.
    let shares = route.starts_with("/api/bots/{id}/servers/{server}/queue");
    if shares
        || route.ends_with("/music/cookies")
        || route.ends_with("/music/cookies/test")
        || own.contains(&route)
        || (method == Method::DELETE && route == "/api/bots/{id}")
    {
        return Level::Owner;
    }
    match *method {
        // Was über einzelne Mitglieder gespeichert ist, geht nur an, wer es auch löschen darf.
        _ if route == "/api/bots/{id}/servers/{server}/members/{user}" => Level::Edit,
        // Das Protokoll nennt Befehle und Fehler, das braucht nur, wer etwas ändern kann.
        _ if route == "/api/bots/{id}/log" => Level::Edit,
        // Alte Regeln und Namen können Dinge enthalten, die absichtlich weg sind.
        _ if route == "/api/bots/{id}/configs" => Level::Edit,
        // Die Liste nennt nur, was jemand auslösen kann.
        _ if route == "/api/bots/{id}/servers/{server}/actions" => Level::Edit,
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
struct SignIn {
    name: String,
    password: String,
    /// Fehlt, bis der Server danach fragt.
    code: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Password {
    password: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Code {
    code: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Both {
    password: String,
    code: String,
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
    let guest = match (&found, a.guest_token(&headers)) {
        (None, Some(token)) => a.auth.guest(token).await?,
        _ => None,
    };
    let texts = a.texts().await?;
    let rules = a.auth.limits().await?;
    let legal = json!({
        "imprint": !texts.imprint.is_empty(),
        "privacy": !texts.privacy.is_empty(),
    });
    if let Some(guest) = guest {
        return Ok(Json(json!({
            "signed_in": true,
            "guest": true,
            "profile": auth::id(&format!("guest:{}", guest.user)),
            "name": guest.name,
            "admin": false,
            "bots": 0,
            "users": false,
            "history": false,
            "must": false,
            "passkeys": false,
            "legal": legal,
        })));
    }
    Ok(Json(match found {
        Some((who, _)) => json!({
            "signed_in": true,
            // Für lokale Einstellungen, auch nach Umbenennen oder erneuter Vergabe eines Namens.
            "profile": auth::id(&format!("account:{}", who.id)),
            "name": who.name,
            "admin": who.admin,
            "bots": who.bots,
            "users": who.users,
            "history": who.history,
            "must": who.must,
            "short": who.short,
            "length": rules.length,
            "load": who.admin || rules.load,
            "version": release::OWN,
            "newer": a.news.get().filter(|_| who.admin).and_then(|news| news.newer()),
            "tastes": a.auth.tastes(who.id).await?,
            "passkeys": a.site(&headers).is_ok(),
            "legal": legal,
        }),
        None => json!({
            "signed_in": false,
            "accounts": a.auth.has_accounts().await?,
            "local": !a.is_outside(&headers),
            "length": rules.length,
            "passkeys": a.site(&headers).is_ok(),
            "mail": a.auth.mailer().await?.is_some(),
            "discord": a.auth.discord().await?.is_some(),
            "legal": legal,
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
    Ok(a.welcome(&headers, &token).await)
}

async fn sign_in(
    State(a): State<Arc<Access>>,
    headers: HeaderMap,
    body: Input<SignIn>,
) -> ApiResult<Response> {
    let SignIn {
        name,
        password,
        code,
    } = parse(body)?;
    let source = a.source(&headers);
    let mark = a.mark(&headers);
    match a
        .auth
        .enter(&source, mark.as_deref(), name, password, code)
        .await
    {
        Err(Denied::Second) => {
            Ok((StatusCode::ACCEPTED, Json(json!({ "second": true }))).into_response())
        }
        other => Ok(a.welcome(&headers, &other?).await),
    }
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
    let (token, name, old) = a.auth.join(token, name, password).await?;
    let what = match old {
        None => "Konto angelegt",
        Some(_) => "Neues Passwort festgelegt",
    };
    if let Some(account) = old {
        a.auth.notify(&account, Notice::Password).await;
    }
    a.auth.record(&name, "", what, &a.source(&headers)).await;
    Ok(match token {
        Some(token) => a.welcome(&headers, &token).await,
        None => StatusCode::NO_CONTENT.into_response(),
    })
}

async fn second(
    State(a): State<Arc<Access>>,
    Extension(who): Extension<Who>,
) -> ApiResult<Json<Second>> {
    Ok(Json(a.auth.second(who.id).await?))
}

/// 401 hieße „nicht angemeldet“.
pub fn wrong_password(e: Denied) -> ApiError {
    match e {
        Denied::Wrong => ApiError::new(StatusCode::BAD_REQUEST, "Das Passwort stimmt nicht."),
        other => other.into(),
    }
}

async fn begin_second(
    State(a): State<Arc<Access>>,
    Extension(who): Extension<Who>,
    headers: HeaderMap,
    body: Input<Password>,
) -> ApiResult<Json<Setup>> {
    let Password { password } = parse(body)?;
    let source = a.source(&headers);
    let setup = a.auth.begin_second(&source, who.id, password).await;
    setup.map(Json).map_err(wrong_password)
}

async fn confirm_second(
    State(a): State<Arc<Access>>,
    Extension(who): Extension<Who>,
    headers: HeaderMap,
    body: Input<Code>,
) -> ApiResult<Response> {
    let code = parse(body)?.code;
    let (spares, token) = a.auth.confirm_second(who.id.clone(), code).await?;
    let what = "Zwei-Faktor-Anmeldung eingeschaltet";
    a.auth.log(&who, "", what).await;
    a.auth.notify(&who.id, Notice::Second(true)).await;
    let (parts, _) = a.welcome(&headers, &token).await.into_parts();
    Ok((parts.headers, Json(json!({ "spares": spares }))).into_response())
}

async fn stop_second(
    State(a): State<Arc<Access>>,
    Extension(who): Extension<Who>,
    headers: HeaderMap,
    body: Input<Both>,
) -> ApiResult<StatusCode> {
    let Both { password, code } = parse(body)?;
    let source = a.source(&headers);
    let account = who.id.clone();
    let done = a.auth.stop_second(&source, account, password, code).await;
    done.map_err(wrong_password)?;
    let what = "Zwei-Faktor-Anmeldung ausgeschaltet";
    a.auth.log(&who, "", what).await;
    a.auth.notify(&who.id, Notice::Second(false)).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn renew_spares(
    State(a): State<Arc<Access>>,
    Extension(who): Extension<Who>,
    headers: HeaderMap,
    body: Input<Both>,
) -> ApiResult<Json<serde_json::Value>> {
    let Both { password, code } = parse(body)?;
    let source = a.source(&headers);
    let account = who.id.clone();
    let spares = a.auth.renew_spares(&source, account, password, code).await;
    let spares = spares.map_err(wrong_password)?;
    a.auth.log(&who, "", "Neue Ersatzcodes").await;
    Ok(Json(json!({ "spares": spares })))
}

async fn rename(
    State(a): State<Arc<Access>>,
    Extension(who): Extension<Who>,
    body: Input<Name>,
) -> ApiResult<StatusCode> {
    let name = a.auth.rename(who.id.clone(), parse(body)?.name).await?;
    let what = format!("Konto umbenannt in {name}");
    a.auth.log(&who, "", what).await;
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
    let account = who.id.clone();
    let token = match a.auth.change_password(&source, account, old, new).await {
        // 401 hieße „nicht angemeldet“.
        Err(Denied::Wrong) => {
            let text = "Das bisherige Passwort stimmt nicht.";
            return Err(ApiError::new(StatusCode::BAD_REQUEST, text));
        }
        other => other?,
    };
    a.auth.log(&who, "", "Passwort geändert").await;
    a.auth.notify(&who.id, Notice::Password).await;
    Ok(a.welcome(&headers, &token).await)
}

async fn sign_out(State(a): State<Arc<Access>>, headers: HeaderMap) -> ApiResult<Response> {
    if let Some(token) = a.token(&headers) {
        a.auth.sign_out(token).await?;
    }
    if let Some(token) = a.guest_token(&headers) {
        a.auth.sign_out_guest(token).await?;
    }
    let mut res = a.cookie(&headers, "");
    let guest = a.cookie_line(&headers, a.guest_name(&headers), "", 0);
    guests::add_cookie(&mut res, guest);
    Ok(res)
}

async fn sign_out_everywhere(
    State(a): State<Arc<Access>>,
    Extension(who): Extension<Who>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    a.auth.sign_out_everywhere(who.id).await?;
    Ok(a.cookie(&headers, ""))
}

#[cfg(test)]
mod tests {
    use axum::body::Body;
    use tower::ServiceExt;

    use super::*;

    #[test]
    fn accounts_and_rights_need_a_fresh_confirmation() {
        for (method, route, expected) in [
            (Method::GET, "/api/users", false),
            (Method::PUT, "/api/users/{account}", true),
            (Method::POST, "/api/users/{account}/password", true),
            (Method::POST, "/api/invites", true),
            (Method::PUT, "/api/groups/{group}", true),
            (Method::PUT, "/api/mailer", true),
            (Method::POST, "/api/watchers", true),
            (Method::POST, "/api/passkeys", true),
            (Method::GET, "/api/passkeys/new", true),
            (Method::GET, "/api/passkeys", false),
            (Method::DELETE, "/api/passkeys/{key}", true),
            (Method::PUT, "/api/contact", true),
            (Method::PUT, "/api/bots/{id}/rights", true),
            (Method::DELETE, "/api/bots/{id}", true),
            (Method::PUT, "/api/bots/{id}", false),
            (Method::POST, "/api/bots/{id}/start", false),
            (Method::POST, "/api/confirm", false),
            (Method::POST, "/api/logout", false),
        ] {
            assert_eq!(is_delicate(&method, route), expected, "{method} {route}");
        }
    }

    #[tokio::test]
    async fn an_unlocked_device_is_not_enough_for_delicate_changes() {
        const PASSWORD: &str = "ein langes Passwort";
        let access = Access::new(Auth::in_memory(), None).unwrap();
        let token = access.auth.set_up("Chef".into(), PASSWORD.into());
        let token = token.await.unwrap();
        let all = Router::new()
            .merge(super::super::own::routes(access.clone()))
            .merge(super::super::users::routes(access.clone()))
            .layer(axum::middleware::from_fn_with_state(
                access.clone(),
                require,
            ));
        let send = |method: &str, path: &str, body: serde_json::Value| {
            let req = Request::builder()
                .method(method)
                .uri(path)
                .header(header::HOST, "127.0.0.1:9090")
                .header(header::COOKIE, format!("bmi_session={token}"))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string()));
            let all = all.clone();
            async move { all.oneshot(req.unwrap()).await.unwrap().status() }
        };
        let invite = || send("POST", "/api/invites", json!({"admin": false, "bots": 0}));
        // Direkt nach dem Anmelden geht es ohne Nachfrage.
        assert_eq!(invite().await, StatusCode::OK);
        access
            .auth
            .execute("UPDATE sessions SET proven = proven - 600");
        assert_eq!(invite().await, StatusCode::PRECONDITION_REQUIRED);
        let wrong = send("POST", "/api/confirm", json!({"password": "geraten"}));
        assert_eq!(wrong.await, StatusCode::BAD_REQUEST);
        assert_eq!(invite().await, StatusCode::PRECONDITION_REQUIRED);
        let right = send("POST", "/api/confirm", json!({"password": PASSWORD}));
        assert_eq!(right.await, StatusCode::NO_CONTENT);
        assert_eq!(invite().await, StatusCode::OK);
    }
}
