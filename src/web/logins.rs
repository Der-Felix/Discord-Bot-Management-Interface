//! Anmeldungen bei YouTube, die zu einem Konto gehören, und wo sie gelten.
//!
//! Jedes Konto sieht nur seine eigenen. Zuweisen kann es sie den Bots, die ihm gehören, und
//! ihren Servern, Admins auch allen Bots. Zurücknehmen geht immer, auch ohne Recht am Bot.

use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::Arc,
    time::Duration,
};

use axum::{
    extract::{rejection::JsonRejection, DefaultBodyLimit, Path as Params, State},
    http::StatusCode,
    routing::{get, post, put},
    Extension, Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use tokio::sync::Semaphore;
use uuid::Uuid;

use super::{
    parse,
    sources::{invalid, io_error, root, WRITES},
    upload, Access, ApiError, ApiResult, Bots,
};
use crate::{
    auth::{Level, Who},
    discord::{
        cookies::{self, Health},
        kit::now,
        logins::{self, About, Place},
        probe, Probe,
    },
};

type Input<T> = Result<Json<T>, JsonRejection>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct New {
    name: String,
    /// Der Umschlag aus `web/upload.js`.
    file: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    name: Option<String>,
    file: Option<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Assign {
    /// Fehlt für alle Bots.
    bot: Option<String>,
    /// Fehlt für alle Server des Bots.
    server: Option<String>,
    on: bool,
}

pub(super) fn routes() -> Router<Bots> {
    let large = || DefaultBodyLimit::max(upload::MAX_BODY);
    Router::new()
        .route(
            "/api/logins",
            get(list).post(begin).put(create).layer(large()),
        )
        .route(
            "/api/logins/{login}",
            post(begin_again).put(change).delete(remove).layer(large()),
        )
        .route("/api/logins/{login}/test", post(test))
        .route("/api/logins/{login}/places", put(assign))
}

fn missing() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "Diese Anmeldung gibt es nicht.")
}

/// Eine fremde Anmeldung sieht aus, als gäbe es sie nicht.
fn mine(root: &Path, who: &Who, login: Uuid) -> ApiResult<About> {
    let about = logins::about(root, login);
    about
        .filter(|about| about.owner == who.id)
        .ok_or_else(missing)
}

fn number(raw: &str) -> ApiResult<Uuid> {
    let id = Uuid::parse_str(raw).ok();
    // Nur eine Schreibweise, sonst gäbe es mehrere Wege zum selben Ordner.
    id.filter(|id| id.to_string() == raw).ok_or_else(missing)
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce(&Path) -> ApiResult<T> + Send + 'static,
) -> ApiResult<T> {
    let done = tokio::task::spawn_blocking(move || work(&root())).await;
    done.map_err(|_| io_error())?
}

/// Schreibt nie gleichzeitig mit einem anderen, auch wenn der Browser vorher aufgibt.
async fn locked<T: Send + 'static>(
    work: impl FnOnce(&Path) -> ApiResult<T> + Send + 'static,
) -> ApiResult<T> {
    let guard = WRITES.lock().await;
    blocking(move |root| {
        let _guard = guard;
        work(root)
    })
    .await
}

/// Fügt hinzu, was YouTube zuletzt von einer Anmeldung hielt, falls das bekannt ist.
pub(super) fn describe(into: &mut Map<String, Value>, health: &Health) {
    if let Some(ok) = health.ok {
        into.insert("ok".into(), ok.into());
    }
    if let Some((since, why)) = health.bad {
        into.insert("bad".into(), json!({ "since": since, "why": why }));
    }
}

fn spot(place: Place) -> Map<String, Value> {
    // Servernummern sind für JavaScript zu groß.
    let server = place.guild.map(|guild| guild.to_string());
    let bot = place.bot.map(|bot| bot.to_string());
    let spot = json!({ "bot": bot, "server": server });
    spot.as_object().cloned().unwrap_or_default()
}

/// Alle eigenen Anmeldungen mit den Stellen, an denen sie gelten.
fn own(root: &Path, owner: &str) -> Vec<(Uuid, About, Vec<Place>)> {
    let places = logins::places(root);
    let own = logins::all(root).into_iter();
    own.filter(|(_, about)| about.owner == owner)
        .map(|(id, about)| {
            let used = places.iter().filter(|(_, linked)| *linked == Some(id));
            let used = used.map(|(place, _)| *place).collect();
            (id, about, used)
        })
        .collect()
}

/// Für die Auskunft über das eigene Konto.
pub(super) async fn about(account: String) -> ApiResult<Value> {
    blocking(move |root| {
        let own = own(root, &account).into_iter();
        let own = own.map(|(id, about, used)| {
            json!({
                "name": about.name,
                "angelegt": about.created,
                "datei_vom": cookies::saved(&logins::home(root, id)),
                "zugewiesen": used.into_iter().map(spot).collect::<Vec<_>>(),
            })
        });
        Ok(own.collect())
    })
    .await
}

async fn list(
    State(bots): State<Bots>,
    Extension(a): Extension<Arc<Access>>,
    Extension(who): Extension<Who>,
) -> ApiResult<Json<Value>> {
    let owned = owned(&bots, &a, &who).await?;
    blocking(move |root| {
        let logins = own(root, &who.id).into_iter().map(|(id, about, used)| {
            let mut one = Map::new();
            one.insert("id".into(), id.to_string().into());
            one.insert("name".into(), about.name.into());
            one.insert("created".into(), about.created.into());
            let home = logins::home(root, id);
            one.insert("saved".into(), json!(cookies::saved(&home)));
            one.insert("used".into(), used.into_iter().map(spot).collect());
            describe(&mut one, &cookies::health(&home));
            Value::Object(one)
        });
        let logins: Vec<_> = logins.collect();
        let places = logins::places(root).into_iter();
        let places = places.filter(|(place, _)| match place.bot {
            Some(bot) => owned.contains(&bot),
            None => who.admin,
        });
        let places = places.map(|(place, linked)| {
            let mut one = spot(place);
            belongs(&mut one, root, &who, linked);
            describe(&mut one, &cookies::health(&place.folder(root)));
            Value::Object(one)
        });
        let places: Vec<_> = places.collect();
        Ok(Json(json!({ "logins": logins, "places": places })))
    })
    .await
}

/// Welche Anmeldung an einer Stelle gilt. Von einer fremden erfährt niemand mehr, als dass
/// es sie gibt.
pub(super) fn belongs(into: &mut Map<String, Value>, root: &Path, who: &Who, linked: Option<Uuid>) {
    let Some(login) = linked else { return };
    match mine(root, who, login) {
        Ok(_) => into.insert("login".into(), login.to_string().into()),
        Err(_) => into.insert("foreign".into(), true.into()),
    };
}

/// Die Bots, deren Anmeldungen dieses Konto ändern darf.
async fn owned(bots: &Bots, a: &Access, who: &Who) -> ApiResult<HashSet<Uuid>> {
    let rights = match who.admin {
        true => Default::default(),
        false => a.auth.rights(who.id.clone()).await?,
    };
    let all = bots.list().await.into_iter();
    let own = all.filter(|bot| who.admin || rights.of(&bot.id) == Some(Level::Owner));
    Ok(own
        .filter_map(|bot| Uuid::parse_str(&bot.id).ok())
        .collect())
}

fn context(who: &Who, login: Option<Uuid>) -> String {
    match login {
        Some(login) => format!("logins/{}/{login}", who.session),
        None => format!("logins/{}/new", who.session),
    }
}

fn issue(context: &str) -> ApiResult<Json<Value>> {
    let issued = upload::issue(context);
    let issued = issued.map_err(|text| ApiError::new(StatusCode::SERVICE_UNAVAILABLE, text));
    issued.map(Json)
}

async fn begin(Extension(who): Extension<Who>) -> ApiResult<Json<Value>> {
    issue(&context(&who, None))
}

async fn create(Extension(who): Extension<Who>, body: Input<New>) -> ApiResult<Json<Value>> {
    let New { name, file } = parse(body)?;
    locked(move |root| {
        let text = upload::open(&context(&who, None), file);
        let id = text.and_then(|text| logins::create(root, &who.id, &name, &text));
        let id = id.map_err(|text| invalid(&text))?;
        Ok(Json(json!({ "id": id.to_string() })))
    })
    .await
}

async fn begin_again(
    Extension(who): Extension<Who>,
    Params(login): Params<String>,
) -> ApiResult<Json<Value>> {
    let login = number(&login)?;
    blocking(move |root| {
        mine(root, &who, login)?;
        issue(&context(&who, Some(login)))
    })
    .await
}

async fn change(
    Extension(who): Extension<Who>,
    Params(login): Params<String>,
    body: Input<Change>,
) -> ApiResult<StatusCode> {
    let login = number(&login)?;
    let Change { name, file } = parse(body)?;
    if name.is_none() && file.is_none() {
        return Err(invalid("Gib einen neuen Namen oder eine neue Datei an."));
    }
    locked(move |root| {
        mine(root, &who, login)?;
        let done = || {
            if let Some(file) = file {
                let text = upload::open(&context(&who, Some(login)), file)?;
                logins::renew(root, login, &text)?;
            }
            name.map_or(Ok(()), |name| logins::rename(root, login, &name))
        };
        done().map_err(|text: String| invalid(&text))?;
        Ok(StatusCode::NO_CONTENT)
    })
    .await
}

async fn remove(
    Extension(who): Extension<Who>,
    Params(login): Params<String>,
) -> ApiResult<StatusCode> {
    let login = number(&login)?;
    locked(move |root| {
        mine(root, &who, login)?;
        logins::delete(root, login).map_err(|text| invalid(&text))?;
        Ok(StatusCode::NO_CONTENT)
    })
    .await
}

async fn assign(
    State(bots): State<Bots>,
    Extension(a): Extension<Arc<Access>>,
    Extension(who): Extension<Who>,
    Params(login): Params<String>,
    body: Input<Assign>,
) -> ApiResult<StatusCode> {
    let login = number(&login)?;
    let Assign { bot, server, on } = parse(body)?;
    let nowhere = || ApiError::new(StatusCode::NOT_FOUND, "Bot oder Server nicht gefunden.");
    let place = Place {
        bot: match &bot {
            Some(raw) => Some(number(raw).map_err(|_| nowhere())?),
            None => None,
        },
        guild: match &server {
            Some(_) if bot.is_none() => return Err(nowhere()),
            Some(raw) => Some(raw.parse().map_err(|_| nowhere())?),
            None => None,
        },
    };
    // Bis zum Ende, sonst fehlte im Verlauf, was trotzdem gilt.
    super::settings::finish(async move {
        // Vor der Prüfung, damit der Bot nicht dazwischen verschwindet.
        let guard = WRITES.lock().await;
        let mut title = String::new();
        if on {
            match place.bot {
                None if who.admin => {}
                None => {
                    let text = "Für alle Bots können das nur Admins.";
                    return Err(ApiError::new(StatusCode::FORBIDDEN, text));
                }
                Some(id) if !owned(&bots, &a, &who).await?.contains(&id) => return Err(nowhere()),
                Some(id) => {
                    let id = id.to_string();
                    let all = bots.list().await.into_iter();
                    let bot = all.into_iter().find(|bot| bot.id == id);
                    let bot = bot.ok_or_else(nowhere)?;
                    if let Some(server) = &server {
                        if !bot.servers.iter().any(|known| known.id == *server) {
                            return Err(nowhere());
                        }
                    }
                    title = bot.name;
                }
            }
        } else if let Some(bot) = &bot {
            title = bots.name(bot).await.unwrap_or_default();
        }
        let me = who.clone();
        blocking(move |root| {
            let _guard = guard;
            mine(root, &me, login)?;
            let done = match on {
                true => logins::assign(root, login, place),
                false => logins::release(root, login, place),
            };
            done.map_err(|text| invalid(&text))
        })
        .await?;
        let what = match on {
            true => "YouTube-Anmeldung zugewiesen",
            false => "YouTube-Anmeldung weggenommen",
        };
        a.auth.log(&who, &title, what).await;
        Ok(StatusCode::NO_CONTENT)
    })
    .await
}

async fn test(
    Extension(who): Extension<Who>,
    Params(login): Params<String>,
) -> ApiResult<Json<Value>> {
    let login = number(&login)?;
    let home = blocking(move |root| {
        mine(root, &who, login)?;
        Ok(logins::home(root, login))
    });
    ask_youtube(&home.await?, true).await
}

/// Prüft die Anmeldung in einer Ablage. `known`: Wer fragt, muss davon keine Mail bekommen.
pub(super) async fn ask_youtube(home: &Path, known: bool) -> ApiResult<Json<Value>> {
    static PLACES: Semaphore = Semaphore::const_new(2);
    let place = tokio::time::timeout(Duration::from_secs(5), PLACES.acquire()).await;
    let Ok(Ok(_place)) = place else {
        let text = "Gerade laufen schon andere Prüfungen. Versuch es in einer Minute noch einmal.";
        return Err(ApiError::new(StatusCode::TOO_MANY_REQUESTS, text));
    };
    let result = probe(home).await;
    if known && matches!(result, Probe::Expired | Probe::Refused) {
        let home = home.to_owned();
        let _ = tokio::task::spawn_blocking(move || cookies::told(&home)).await;
    }
    Ok(Json(json!({ "result": result })))
}

/// Löscht alle Anmeldungen eines Kontos, das es nicht mehr gibt.
pub(super) async fn forget_account(account: String) {
    let done = locked(move |root| {
        logins::forget(root, |owner| owner != account).map_err(|text| invalid(&text))
    });
    if done.await.is_err() {
        // Der nächste Programmstart versucht es noch einmal.
        tracing::warn!("Anmeldungen des gelöschten Kontos konnten nicht entfernt werden");
    }
}

const NOTICE: &str = "YouTube nimmt sie nicht mehr an, meist weil der Browser sie erneuert hat. \
    Manche Videos laden deshalb nicht mehr.\n\nExportiere die Cookies noch einmal und lade sie \
    im Dashboard hoch";

/// Eine Nachricht über eine Anmeldung, die seit Kurzem nicht mehr gilt.
#[derive(Debug, PartialEq)]
enum News {
    /// Gehört zu einem Konto. Dazu ihr Name und die Bots, die sie benutzen.
    Login(String, String, HashSet<Option<Uuid>>),
    /// Liegt direkt bei einem Bot oder gilt für alle.
    Place(Option<Uuid>),
}

/// Sucht Ablehnungen, von denen noch niemand weiß, und merkt sie als gemeldet vor.
fn news(root: &Path, now: u64) -> Vec<News> {
    let places = logins::places(root);
    let fresh = |home: &Path| {
        let fresh = cookies::health(home).is_news(now);
        if fresh {
            // Vorher: Lieber eine Mail zu wenig als jede Minute eine.
            cookies::told(home);
        }
        fresh
    };
    let mut news = vec![];
    for (id, about) in logins::all(root) {
        if fresh(&logins::home(root, id)) {
            let used = places.iter().filter(|(_, linked)| *linked == Some(id));
            let used = used.map(|(place, _)| place.bot).collect();
            news.push(News::Login(about.owner, about.name, used));
        }
    }
    let direct = places.iter().filter(|(_, linked)| linked.is_none());
    let direct = direct.filter(|(place, _)| fresh(&place.folder(root)));
    news.extend(direct.map(|(place, _)| News::Place(place.bot)));
    news
}

/// Meldet per Mail, wenn YouTube eine Anmeldung nicht mehr annimmt.
pub async fn watch(access: Arc<Access>, bots: Bots) {
    if let Ok(accounts) = access.auth.accounts().await {
        let known: HashSet<_> = accounts.into_iter().map(|account| account.id).collect();
        let done = locked(move |root| {
            logins::forget(root, |owner| known.contains(owner)).map_err(|text| invalid(&text))
        });
        if done.await.is_err() {
            tracing::warn!("Anmeldungen gelöschter Konten konnten nicht entfernt werden");
        }
    }
    let mut beat = tokio::time::interval(Duration::from_secs(60));
    beat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        beat.tick().await;
        let found = locked(|root| Ok(news(root, now()))).await;
        let found = found.unwrap_or_default();
        if !found.is_empty() {
            let names = bots.list().await.into_iter();
            let names = names.map(|bot| (bot.id, bot.name)).collect();
            tell(&access, found, names).await;
        }
    }
}

async fn tell(access: &Access, news: Vec<News>, names: HashMap<String, String>) {
    let subject = "YouTube-Anmeldung gilt nicht mehr";
    let name = |bot: Uuid| names.get(&bot.to_string()).map_or("", String::as_str);
    for one in news {
        match one {
            News::Login(owner, login, used) => {
                let mut bots: Vec<_> = used.iter().flatten().map(|bot| name(*bot)).collect();
                bots.sort_unstable();
                if used.contains(&None) {
                    bots.push("alle Bots ohne eigene Anmeldung");
                }
                let bots = match bots.is_empty() {
                    true => String::new(),
                    false => format!("\n\nBetroffen: {}.", bots.join(", ")),
                };
                let text = format!(
                    "die YouTube-Anmeldung „{login}“ gilt nicht mehr. {NOTICE}: Dein Konto, \
                     Bereich „YouTube“, dort „Datei ersetzen“. Danach gilt sie überall \
                     wieder.{bots}"
                );
                access.auth.report_login(owner, subject, &text).await;
            }
            News::Place(Some(bot)) => {
                let text = format!(
                    "die YouTube-Anmeldung von {} gilt nicht mehr. {NOTICE}: Musikquellen, \
                     „YouTube-Anmeldung“.",
                    name(bot)
                );
                let bot = bot.to_string();
                access.auth.report_outage(&bot, subject, &text).await;
            }
            News::Place(None) => {
                let text = format!(
                    "die YouTube-Anmeldung für alle Bots gilt nicht mehr. {NOTICE}: \
                     Musikquellen, „YouTube-Anmeldung“."
                );
                access.auth.report_outage("", subject, &text).await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discord::cookies::Why;

    #[test]
    fn every_rejection_is_reported_once() {
        let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
        let line = ".youtube.com\tTRUE\t/\tTRUE\t1893456000\tLOGIN_INFO\tx";
        let (one, two) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let at = |bot, guild| Place { bot, guild };
        let login = logins::create(&root, "ich", "Musik", line).unwrap();
        logins::assign(&root, login, at(Some(one), Some(5))).unwrap();
        logins::assign(&root, login, at(Some(one), Some(6))).unwrap();
        cookies::save(&at(Some(two), None).folder(&root), line).unwrap();
        cookies::save(&root, line).unwrap();
        let day = now() + 2 * 24 * 60 * 60;
        assert!(news(&root, day).is_empty(), "alle gelten noch");

        for place in [at(Some(one), Some(5)), at(Some(two), None), at(None, None)] {
            cookies::reject(&place.folder(&root), Why::Expired);
        }
        let mut found = news(&root, day);
        assert_eq!(found.len(), 3, "{found:?}");
        assert_eq!(
            found.remove(0),
            News::Login("ich".into(), "Musik".into(), [Some(one)].into())
        );
        assert!(found.contains(&News::Place(Some(two))) && found.contains(&News::Place(None)));
        assert!(news(&root, day).is_empty(), "nur einmal");
        std::fs::remove_dir_all(root).unwrap();
    }
}
