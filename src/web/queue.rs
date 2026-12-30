//! Die Warteschlange im Browser, auch ohne Konto. Zugang gibt ein Link, den der Besitzer
//! des Bots anlegt, siehe `uptime::queues`.
//!
//! Der Schluessel steht in der Adresse hinter `#`. Dort sehen ihn weder Proxys noch
//! Protokolle, die Seite schickt ihn in einer eigenen Kopfzeile. Fremde Seiten koennen die
//! nicht setzen, und Cookies gibt es hier nicht.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::{
    body::Bytes,
    extract::{Path, State},
    http::{header, HeaderMap, HeaderValue, Method, StatusCode},
    response::{IntoResponse, Response},
    routing::{delete, get},
    Extension, Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};

use super::{parse, settings, uptime::Input, Access, ApiError, ApiResult, Bots};
use crate::{
    auth::wider,
    discord::remote::{wish, Order},
    fleet::{self, Fleet},
    manager::{lock, Manager},
    uptime::{
        queues::{Level, Link, NewLink},
        Monitor,
    },
};

pub const HEADER: &str = "x-bmi-queue";
/// So lange gilt ein Stand fuer alle, die denselben Link offen haben.
const FRESH: Duration = Duration::from_secs(2);
const PATIENCE: Duration = Duration::from_secs(20);
/// Auftraege je Minute: von einer Adresse und ueber einen Link insgesamt.
const MAX_ORDERS: (u32, u32) = (30, 90);
/// Wuensche starten eine Suche und fuellen die Warteschlange, deshalb viel weniger.
const MAX_WISHES: (u32, u32) = (6, 20);
pub const MAX_BODY: usize = 2048;
/// Ab so vielen wartenden Titeln nimmt ein Link keine mehr an.
const MAX_WAITING: u64 = 50;

type Shared = Extension<Arc<Monitor>>;

/// Wege im Dashboard, nur fuer den Besitzer des Bots.
pub fn routes() -> Router<Bots> {
    Router::new()
        .route("/api/bots/{id}/servers/{server}/queue", get(list).post(add))
        .route(
            "/api/bots/{id}/servers/{server}/queue/{link}",
            delete(remove),
        )
}

async fn list(
    Extension(m): Shared,
    Path((bot, server)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let links = m.queues_of(&bot, &server);
    let links: Vec<&Link> = links.iter().map(AsRef::as_ref).collect();
    Ok(Json(json!({
        "links": links,
        "start": format!("{}/musik#", m.home()),
        "shown": m.is_shown(&bot),
        "local": m.url().is_none(),
    })))
}

async fn add(
    State(bots): State<Bots>,
    Extension(m): Shared,
    Path((bot, server)): Path<(String, String)>,
    body: Input<NewLink>,
) -> ApiResult<Json<Value>> {
    let new = parse(body)?;
    let found = bots.list().await.into_iter().find(|own| own.id == bot);
    let found = found.ok_or(crate::manager::ManagerError::NotFound)?;
    if !found.servers.iter().any(|own| own.id == server) {
        let text = "Diesen Server gibt es bei diesem Bot nicht.";
        return Err(ApiError::new(StatusCode::NOT_FOUND, text));
    }
    let key = m.add_queue(&bot, &server, new).await?;
    let Json(mut all) = list(Extension(m), Path((bot, server))).await?;
    all["key"] = json!(key);
    Ok(Json(all))
}

async fn remove(
    Extension(m): Shared,
    Path((bot, server, link)): Path<(String, String, String)>,
) -> ApiResult<Json<Value>> {
    m.remove_queue(&bot, &server, &link).await?;
    list(Extension(m), Path((bot, server))).await
}

/// Der letzte Stand eines Links. Fragen viele zugleich, holt ihn nur einer.
type Last = Arc<tokio::sync::Mutex<Option<(Instant, Bytes)>>>;

/// Was die oeffentliche Seite fuer die Warteschlange braucht.
pub struct Desk {
    pub monitor: Arc<Monitor>,
    pub access: Arc<Access>,
    last: Mutex<HashMap<String, Last>>,
}

/// Was ueber einen Link ueberhaupt geht. Klang, Kanal und Stopp bleiben im Dashboard.
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
pub enum Ask {
    Play { query: String },
    Pause,
    Resume,
    Skip,
    Shuffle,
    Remove { number: usize, title: String },
}

impl Desk {
    pub fn new(monitor: Arc<Monitor>, access: Arc<Access>) -> Arc<Self> {
        Arc::new(Self {
            monitor,
            access,
            last: Mutex::default(),
        })
    }

    fn link(&self, headers: &HeaderMap) -> ApiResult<Arc<Link>> {
        let limits = &self.access.limits;
        let source = self.access.source(headers);
        if !limits.allow_up_to(&format!("queue {source}"), 240) {
            return Err(slower());
        }
        let key = headers.get(HEADER).and_then(|key| key.to_str().ok());
        let link = key.and_then(|key| self.monitor.queue(key));
        let gone = "Dieser Link gilt nicht mehr. Frag nach einem neuen.";
        link.ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, gone))
    }

    fn may(&self, link: &Link, headers: &HeaderMap, wishes: bool) -> bool {
        let (what, (own, all)) = match wishes {
            true => ("wish", MAX_WISHES),
            false => ("order", MAX_ORDERS),
        };
        let source = self.access.source(headers);
        let few = |name: String, most| self.access.limits.allow_up_to(&name, most);
        // Sonst verbraucht ein Anschluss mit vielen IPv6-Netzen allein, was fuer alle reicht.
        let wide = wider(&source);
        few(format!("queue-{what} {source}"), own)
            && wide.is_none_or(|wide| few(format!("queue-{what} {wide}"), 2 * own))
            && few(format!("queue-{what} {}", link.id), all)
    }

    fn last(&self, link: &str) -> Last {
        let mut all = lock(&self.last);
        if all.len() > 200 {
            // Staende von Links, die es nicht mehr gibt. Wer gerade wartet, behaelt seinen.
            all.retain(|_, last| Arc::strong_count(last) > 1);
        }
        all.entry(link.to_owned()).or_default().clone()
    }
}

fn slower() -> ApiError {
    let text = "Das ging zu schnell. Warte eine Minute.";
    ApiError::new(StatusCode::TOO_MANY_REQUESTS, text)
}

/// Fragt den Bot, gleich in welchem Prozess er laeuft.
async fn ask(bots: &Bots, link: &Link, order: Option<Order>) -> ApiResult<Value> {
    let asked = async {
        match bots {
            Bots::One(m) => ask_here(m, link, order).await,
            Bots::Many(f) => ask_worker(f, link, order).await,
        }
    };
    let busy = || {
        let text = "Der Bot antwortet gerade nicht. Versuche es gleich noch einmal.";
        ApiError::new(StatusCode::SERVICE_UNAVAILABLE, text)
    };
    let answer = tokio::time::timeout(PATIENCE, asked).await;
    answer.unwrap_or_else(|_| Err(busy()))
}

async fn ask_here(m: &Arc<Manager>, link: &Link, order: Option<Order>) -> ApiResult<Value> {
    let place = Path((link.bot.clone(), link.server.clone()));
    let state = match order {
        None => settings::music(State(m.clone()), place).await?,
        Some(order) => settings::steer(State(m.clone()), place, Ok(Json(order))).await?,
    };
    Ok(serde_json::to_value(state.0).unwrap_or_default())
}

async fn ask_worker(f: &Fleet, link: &Link, order: Option<Order>) -> ApiResult<Value> {
    let path = format!("/api/bots/{}/servers/{}/music", link.bot, link.server);
    let (method, body) = match &order {
        None => (Method::GET, Bytes::new()),
        Some(order) => (
            Method::POST,
            serde_json::to_vec(order).unwrap_or_default().into(),
        ),
    };
    let kind = order.map(|_| HeaderValue::from_static("application/json"));
    let acting = fleet::Acting::default();
    let answer = f.pass_on(&link.bot, method, &path, kind, acting, body);
    let answer = answer.await?;
    let value: Value = serde_json::from_slice(&answer.body).unwrap_or_default();
    match answer.status.is_success() {
        true => Ok(value),
        false => {
            let text = value["error"]
                .as_str()
                .unwrap_or("Der Bot antwortet nicht.");
            Err(ApiError::new(answer.status, text))
        }
    }
}

/// Nur was Gaeste angeht. Kanaele, Zuhoerer, Klang und Fehlertexte bleiben drinnen.
fn view(link: &Link, name: &str, state: &Value) -> Bytes {
    // Nur einzeln Genanntes: Herkunft, Adresse und Playlists gehen Gäste nichts an.
    let only = |from: &Value, fields: &[&str]| -> Value {
        let fields = fields.iter();
        fields
            .map(|name| (name.to_string(), from[*name].clone()))
            .collect::<serde_json::Map<_, _>>()
            .into()
    };
    let now = match &state["now"] {
        Value::Null => Value::Null,
        now => only(now, &["title", "seconds", "length", "paused"]),
    };
    let queue = state["queue"].as_array().map(Vec::as_slice);
    let queue = queue.unwrap_or_default().iter();
    let queue: Vec<_> = queue.map(|t| only(t, &["number", "title"])).collect();
    let page = json!({
        "bot": name,
        "name": link.name,
        "level": link.level,
        "ends": link.ends,
        "connected": !state["channel"].is_null(),
        "now": now,
        "queue": queue,
        "waiting": state["waiting"],
    });
    page.to_string().into()
}

fn answer(page: Bytes) -> Response {
    ([(header::CONTENT_TYPE, "application/json")], page).into_response()
}

pub async fn state(State(desk): State<Arc<Desk>>, headers: HeaderMap) -> ApiResult<Response> {
    let link = desk.link(&headers)?;
    let last = desk.last(&link.id);
    let mut last = last.lock().await;
    if let Some((at, page)) = last.as_ref() {
        if at.elapsed() < FRESH {
            return Ok(answer(page.clone()));
        }
    }
    let bots = desk.monitor.bots();
    let name = bots.name(&link.bot).await?;
    let page = view(&link, &name, &ask(bots, &link, None).await?);
    *last = Some((Instant::now(), page.clone()));
    Ok(answer(page))
}

pub async fn order(
    State(desk): State<Arc<Desk>>,
    headers: HeaderMap,
    body: Input<Ask>,
) -> ApiResult<Response> {
    let link = desk.link(&headers)?;
    let mut asked = parse(body)?;
    // Unbrauchbares zaehlt nicht, sonst naehme es anderen den Platz weg.
    if let Ask::Play { query } = &mut asked {
        let found = wish(query);
        *query = found.map_err(|text| ApiError::new(StatusCode::BAD_REQUEST, text))?;
    }
    let wishes = matches!(asked, Ask::Play { .. });
    let needed = if wishes { Level::Wish } else { Level::Steer };
    if link.level < needed {
        let text = "Das erlaubt dieser Link nicht.";
        return Err(ApiError::new(StatusCode::FORBIDDEN, text));
    }
    if !desk.may(&link, &headers, wishes) {
        return Err(slower());
    }
    let conflict = |text: &str| ApiError::new(StatusCode::CONFLICT, text);
    let order = match asked {
        Ask::Play { query } => {
            let state = ask(desk.monitor.bots(), &link, None).await?;
            // In einen Kanal holt den Bot nur, wer auf dem Server ist.
            if state["channel"].is_null() {
                return Err(conflict(
                    "Der Bot ist gerade in keinem Sprachkanal. Holt ihn in Discord mit /play dazu.",
                ));
            }
            if state["waiting"].as_u64().unwrap_or_default() >= MAX_WAITING {
                return Err(conflict("Es warten schon genug Titel. Versuche es später."));
            }
            Order::Play {
                query,
                channel: None,
            }
        }
        Ask::Pause => Order::Pause,
        Ask::Resume => Order::Resume,
        Ask::Skip => Order::Skip,
        Ask::Shuffle => Order::Shuffle,
        Ask::Remove { number, title } => Order::Remove { number, title },
    };
    settings::finish(async move {
        let bots = desk.monitor.bots();
        let state = ask(bots, &link, Some(order)).await?;
        let page = view(&link, &bots.name(&link.bot).await?, &state);
        *desk.last(&link.id).lock().await = Some((Instant::now(), page.clone()));
        Ok(answer(page))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guests_see_music_and_nothing_about_the_server() {
        let link = Link {
            id: "i".into(),
            bot: "b".into(),
            server: "4711".into(),
            name: "Party".into(),
            level: Level::Wish,
            listed: false,
            ends: 5,
        };
        let state = json!({
            "channels": [{"id": "1", "name": "Geheim", "listeners": 2}],
            "channel": "1",
            "now": {"title": "Lied", "seconds": 1, "length": 2, "paused": false,
                    "source": {"site": "geheime-seite", "login": "server"}, "link": "geheimer-link"},
            "queue": [{"number": 1, "title": "Zwei"}],
            "recent": [{"number": 1, "title": "Gestern", "link": null}],
            "playlists": [{"name": "Liste", "titles": 3}],
            "reconnecting": true,
            "waiting": 1,
            "volume": 100,
            "notice": "http://intern",
        });
        let page = view(&link, "Luna", &state);
        let page = std::str::from_utf8(&page).unwrap();
        for inside in [
            "Geheim",
            "4711",
            "intern",
            "volume",
            "listeners",
            "geheime",
            "login",
            "Gestern",
            "Liste",
        ] {
            assert!(!page.contains(inside), "{inside}");
        }
        assert!(page.contains("\"connected\":true") && page.contains("Zwei"));
    }

    #[test]
    fn a_link_never_reaches_sound_channels_or_stop() {
        let read = |v| serde_json::from_value::<Ask>(v);
        assert!(read(json!({"action": "play", "query": "x"})).is_ok());
        for bad in [
            json!({"action": "stop"}),
            json!({"action": "sound", "name": "volume", "value": "200"}),
            json!({"action": "seek", "seconds": 1}),
            json!({"action": "autoplay", "on": true}),
            json!({"action": "play", "query": "x", "channel": "1"}),
        ] {
            assert!(read(bad.clone()).is_err(), "{bad}");
        }
    }
}
