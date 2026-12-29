//! Fruehere Einstellungen ansehen, kopieren, zurueckholen und bei mehreren Bots aendern.
//!
//! Geschrieben wird nur mit der Pruefsumme aus der Vorschau, siehe `configs::Plan`.

use std::collections::{HashMap, HashSet};

use axum::routing::post;
use futures::{stream, StreamExt};
use serde::Deserialize;
use serde_json::{json, Value};

use super::{
    parse, settings::finish, Access, ApiError, ApiResult, Arc, Bots, Extension, HeaderValue, Json,
    JsonRejection, Manager, Method, Path, Router, State, StatusCode,
};
use crate::{
    auth::{Level, Who},
    configs::{self, Change, Order, Outcome, Why},
    fleet::Acting,
    manager::{BotView, Config, ManagerError},
};

/// So viele Bots je Anfrage.
const MOST: usize = 100;
/// So viele verbinden sich gleichzeitig neu.
const AT_ONCE: usize = 8;

type Input<T> = Result<Json<T>, JsonRejection>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Wish {
    bots: Vec<String>,
    change: Change,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Confirmed {
    id: String,
    tag: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Orders {
    bots: Vec<Confirmed>,
    change: Change,
    why: Why,
}

pub fn routes(access: Arc<Access>) -> Router {
    Router::new()
        .route("/api/configs/preview", post(preview))
        .route("/api/configs/apply", post(apply))
        .with_state(access)
}

/// Die gespeicherten Fassungen eines Bots, die aktuelle zuerst.
pub(super) async fn list(
    State(m): State<Arc<Manager>>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let history = m.get(&id)?.history();
    Ok(Json(json!({
        "most": configs::KEPT,
        "revisions": configs::shown(&history),
    })))
}

/// Nur zwischen den Prozessen: Der Hauptprozess hat Anmeldung und Rechte geprueft.
pub(super) async fn change(
    State(m): State<Arc<Manager>>,
    Path(id): Path<String>,
    body: Input<Order>,
) -> ApiResult<Json<Outcome>> {
    let order = parse(body)?;
    finish(async move {
        let result = m.reconfigure(&id, order).await?;
        if result.changed && !m.save().await {
            return Err(ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                super::UNSAVED,
            ));
        }
        Ok(Json(result))
    })
    .await
}

/// Jeder Bot nur einmal, sonst schriebe dieselbe Anfrage ihm zweimal.
fn check<'a>(ids: impl Iterator<Item = &'a String>, change: &Change) -> ApiResult<()> {
    let mut seen = HashSet::new();
    let mut count = 0;
    for id in ids {
        count += 1;
        if !seen.insert(id) {
            let text = "Ein Bot ist doppelt ausgewählt.";
            return Err(ApiError::new(StatusCode::BAD_REQUEST, text));
        }
    }
    if !(1..=MOST).contains(&count) {
        let text = format!("Wähle 1 bis {MOST} Bots aus.");
        return Err(ApiError::new(StatusCode::BAD_REQUEST, text));
    }
    Ok(change.check()?)
}

/// Die Bots, die dieses Konto sieht, und was es mit ihnen darf.
async fn visible(
    a: &Access,
    bots: &Bots,
    who: &Who,
) -> ApiResult<HashMap<String, (BotView, Level)>> {
    let rights = match who.admin {
        true => None,
        false => Some(a.auth.rights(who.id.clone()).await?),
    };
    let level = |id: &str| match &rights {
        None => Some(Level::Owner),
        Some(rights) => rights.of(id),
    };
    let all = bots.list().await.into_iter();
    let all = all.filter_map(|bot| {
        let level = level(&bot.id)?;
        Some((bot.id.clone(), (bot, level)))
    });
    Ok(all.collect())
}

/// Warum es bei einem Bot nicht geht. Wer nichts mit ihm zu tun hat, erfaehrt nicht einmal,
/// dass es ihn gibt.
fn refusal(id: &str, found: Option<&(BotView, Level)>) -> Option<Value> {
    match found {
        None => Some(json!({
            "id": id, "state": "missing",
            "error": "Diesen Bot gibt es nicht mehr, oder du siehst ihn nicht.",
        })),
        Some((bot, level)) if *level < Level::Edit => Some(json!({
            "id": id, "name": bot.name, "state": "forbidden",
            "error": "Du darfst diesen Bot nur ansehen.",
        })),
        Some(_) => None,
    }
}

async fn preview(
    State(a): State<Arc<Access>>,
    Extension(bots): Extension<Bots>,
    Extension(who): Extension<Who>,
    body: Input<Wish>,
) -> ApiResult<Json<Value>> {
    let wish = parse(body)?;
    check(wish.bots.iter(), &wish.change)?;
    let all = visible(&a, &bots, &who).await?;
    let rows = wish.bots.iter().map(|id| {
        let found = all.get(id);
        if let Some(refused) = refusal(id, found) {
            return Ok(refused);
        }
        let Some((bot, _)) = found else {
            return Err(ManagerError::NotFound);
        };
        let before = Config::from(bot);
        let plan = wish.change.plan(&before, bot.status)?;
        Ok(json!({
            "id": id,
            "name": bot.name,
            "state": if plan.outcome.changed { "ready" } else { "same" },
            "status": bot.status,
            "tag": plan.tag,
            "reconnect": plan.outcome.reconnect,
            "before": before,
            "after": plan.after,
            "servers": bot.servers,
            "guilds": bot.guilds,
        }))
    });
    let rows = rows.collect::<Result<Vec<_>, ManagerError>>()?;
    Ok(Json(json!({ "bots": rows })))
}

/// Jeder Bot fuer sich: Scheitert einer, sind die anderen trotzdem geaendert, und die Antwort
/// sagt es zu jedem einzeln.
async fn apply(
    State(a): State<Arc<Access>>,
    Extension(bots): Extension<Bots>,
    Extension(who): Extension<Who>,
    body: Input<Orders>,
) -> ApiResult<Json<Value>> {
    let Orders {
        bots: wanted,
        change,
        why,
    } = parse(body)?;
    let what = match why {
        Why::Restore => "Frühere Einstellungen wiederhergestellt",
        Why::Copy => "Einstellungen von einem anderen Bot kopiert",
        Why::Shared => "Zusammen mit anderen Bots geändert",
        _ => {
            let text = "Diese Art der Änderung gibt es hier nicht.";
            return Err(ApiError::new(StatusCode::BAD_REQUEST, text));
        }
    };
    check(wanted.iter().map(|bot| &bot.id), &change)?;
    finish(async move {
        let all = visible(&a, &bots, &who).await?;
        let (a, bots, all, change, who) = (&a, &bots, &all, &change, &who);
        let work = stream::iter(wanted).map(|Confirmed { id, tag }| async move {
            let found = all.get(&id);
            if let Some(refused) = refusal(&id, found) {
                return refused;
            }
            let name = found.map_or("", |(bot, _)| &bot.name);
            let change = change.clone();
            let done = write(bots, &id, Order { tag, change, why }).await;
            if matches!(
                done,
                Ok(Outcome { changed: true, .. }) | Err(Failed::Unsaved(_))
            ) {
                a.auth.log(who, name, what).await;
            } else if matches!(done, Err(Failed::Unclear)) {
                a.auth
                    .log(who, name, "Ausgang der Konfigurationsänderung unklar")
                    .await;
            }
            let (state, reconnect, error) = match done {
                Ok(done) if done.changed => ("done", done.reconnect, None),
                Ok(_) => ("same", false, None),
                Err(Failed::Unclear) => ("unclear", false, Some(LOST.into())),
                Err(Failed::Unsaved(text)) => ("unsaved", false, Some(text)),
                Err(Failed::Refused(e)) => {
                    let state = match e {
                        ManagerError::Conflict(_) => "conflict",
                        ManagerError::NotFound => "missing",
                        ManagerError::Invalid(_) => "invalid",
                        ManagerError::Unavailable(_) => "failed",
                    };
                    (state, false, Some(ApiError::from(e).1))
                }
            };
            json!({
                "id": id, "name": name, "state": state, "reconnect": reconnect, "error": error,
            })
        });
        let results: Vec<_> = work.buffered(AT_ONCE).collect().await;
        Ok(Json(json!({ "results": results })))
    })
    .await
}

enum Failed {
    Unclear,
    Refused(ManagerError),
    /// Es gilt, liegt aber nicht auf der Platte.
    Unsaved(String),
}

async fn write(bots: &Bots, id: &str, order: Order) -> Result<Outcome, Failed> {
    let unsaved = || Failed::Unsaved(super::UNSAVED.into());
    match bots {
        Bots::One(m) => {
            let done = m.reconfigure(id, order).await.map_err(Failed::Refused)?;
            match !done.changed || m.save().await {
                true => Ok(done),
                false => Err(unsaved()),
            }
        }
        Bots::Many(fleet) => {
            let kind = Some(HeaderValue::from_static("application/json"));
            let body = json!(order).to_string().into();
            let path = format!("/configs/{id}");
            let answer = fleet.pass_on(id, Method::POST, &path, kind, Acting::default(), body);
            let answer = answer.await.map_err(|error| match error {
                ManagerError::Unavailable(_) => Failed::Unclear,
                other => Failed::Refused(other),
            })?;
            let text = || {
                let body: Value = serde_json::from_slice(&answer.body).unwrap_or_default();
                body["error"].as_str().unwrap_or(LOST).to_owned()
            };
            Err(match answer.status {
                StatusCode::OK => {
                    let done = serde_json::from_slice(&answer.body);
                    return done.map_err(|_| Failed::Unclear);
                }
                StatusCode::NOT_FOUND => Failed::Refused(ManagerError::NotFound),
                StatusCode::CONFLICT => Failed::Refused(ManagerError::Conflict(text())),
                StatusCode::BAD_REQUEST => Failed::Refused(ManagerError::Invalid(text())),
                _ if text() == super::UNSAVED => unsaved(),
                _ => Failed::Refused(ManagerError::Unavailable(text())),
            })
        }
    }
}

const LOST: &str =
    "Der Prozess dieses Bots hat nicht geantwortet. Prüfe den Stand mit einer neuen Vorschau.";
