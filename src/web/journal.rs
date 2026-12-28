//! Protokoll eines Bots und „Bot prüfen“.
use std::time::Duration;

use super::{
    parse, settings::finish, ApiError, ApiResult, Arc, Json, JsonRejection, Manager, Path, State,
    StatusCode,
};
use crate::{
    discord::checkup::{self, Finding},
    journal::{self, Entry, MAX_MINUTES},
    manager::Bot,
};
use serde::{Deserialize, Serialize};
use tokio::sync::Semaphore;

/// Jede Prüfung stellt Discord viele Fragen.
static CHECKS: Semaphore = Semaphore::const_new(3);

#[derive(Serialize)]
pub(super) struct View {
    entries: Vec<Entry>,
    /// Bis dahin zeichnet der Bot auch Kleinigkeiten auf, in Sekunden seit 1970.
    detailed: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Detail {
    /// 0 schaltet die ausführliche Aufzeichnung aus.
    minutes: u64,
}

fn view(bot: &Bot) -> Json<View> {
    Json(View {
        entries: bot.journal.entries(),
        detailed: bot.journal.detailed_until(),
    })
}

pub(super) async fn show(
    State(m): State<Arc<Manager>>,
    Path(id): Path<String>,
) -> ApiResult<Json<View>> {
    Ok(view(&*m.get(&id)?))
}

pub(super) async fn detail(
    State(m): State<Arc<Manager>>,
    Path(id): Path<String>,
    body: Result<Json<Detail>, JsonRejection>,
) -> ApiResult<Json<View>> {
    let Detail { minutes } = parse(body)?;
    if minutes > MAX_MINUTES {
        let text = format!("Höchstens {MAX_MINUTES} Minuten am Stück.");
        return Err(ApiError::new(StatusCode::BAD_REQUEST, text));
    }
    let bot = m.get(&id)?;
    bot.journal.set_detailed(minutes);
    Ok(view(&bot))
}

pub(super) async fn clear(
    State(m): State<Arc<Manager>>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    m.get(&id)?.journal.clear();
    Ok(StatusCode::NO_CONTENT)
}

pub(super) async fn check(
    State(m): State<Arc<Manager>>,
    Path(id): Path<String>,
) -> ApiResult<Json<Vec<Finding>>> {
    let bot = m.get(&id)?;
    let Some(token) = bot.token() else {
        let text = "Für diesen Bot ist kein Token hinterlegt.";
        return Err(ApiError::new(StatusCode::CONFLICT, text));
    };
    let Ok(_place) = CHECKS.try_acquire() else {
        let text = "Gerade läuft schon eine Prüfung. Versuche es gleich noch einmal.";
        return Err(ApiError::new(StatusCode::TOO_MANY_REQUESTS, text));
    };
    finish(async move {
        let http = m.http(&token);
        let id = bot.view().application_id.and_then(|id| id.parse().ok());
        if let Some(id) = id.filter(|id| *id != 0) {
            http.set_application_id(serenity::all::ApplicationId::new(id));
        }
        let found = tokio::time::timeout(Duration::from_secs(50), checkup::run(&bot, &http)).await;
        let slow = |_| ApiError::new(StatusCode::BAD_GATEWAY, "Discord antwortet gerade nicht.");
        Ok(Json(found.map_err(slow)?))
    })
    .await
}

/// Meldungen des Programms ohne Bot. `login::require` lässt hier nur Admins durch.
pub(super) async fn program() -> Json<Vec<Entry>> {
    Json(journal::program().entries())
}
