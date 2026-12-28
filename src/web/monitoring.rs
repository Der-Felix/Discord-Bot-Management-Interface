//! Zustand des Dashboards und aller Bots fuer Checkmk.
//!
//! Die Antwort ist ein fertiger Abschnitt eines Agenten mit lokalen Pruefungen. Ein
//! Agent haengt sie unveraendert an, oder Checkmk holt sie als Datenquelle selbst ab.

use std::{collections::HashSet, fmt::Write, sync::Arc};

use axum::{
    extract::{rejection::JsonRejection, Path, State},
    http::{header, HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{delete, get},
    Extension, Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};

use super::{parse, Access, ApiError, ApiResult};
use crate::{
    auth::{Watcher, Who},
    discord::kit::now,
    state,
    uptime::{Health, Monitor},
};

/// Warnung und Alarm: Alter der Sicherung in Sekunden, falsche Passwoerter je Stunde.
const BACKUP: (u64, u64) = (26 * 3600, 50 * 3600);
const FAILURES: (u32, u32) = (20, 100);
/// Kuerzere Aussetzer sind normale Neuverbindungen.
const SHORT: i64 = 120;
const MAX_TEXT: usize = 200;

type Shared = State<Arc<Access>>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Name {
    name: String,
}

pub fn routes(access: Arc<Access>) -> Router {
    Router::new()
        .route("/api/monitoring/checkmk", get(checkmk))
        .route("/api/watchers", get(list).post(add))
        .route("/api/watchers/{watcher}", delete(remove))
        .with_state(access)
}

async fn list(State(a): Shared) -> ApiResult<Json<Vec<Watcher>>> {
    Ok(Json(a.auth.watchers().await?))
}

async fn add(
    State(a): Shared,
    Extension(who): Extension<Who>,
    body: Result<Json<Name>, JsonRejection>,
) -> ApiResult<Json<Value>> {
    let name = parse(body)?.name;
    let token = a.auth.add_watcher(&name).await?;
    let what = format!("Zugang für die Überwachung angelegt: {}", name.trim());
    a.auth.log(&who, "", what).await;
    Ok(Json(json!({ "token": token })))
}

async fn remove(
    State(a): Shared,
    Extension(who): Extension<Who>,
    Path(watcher): Path<String>,
) -> ApiResult<StatusCode> {
    a.auth.remove_watcher(watcher).await?;
    let what = "Zugang für die Überwachung entfernt";
    a.auth.log(&who, "", what).await;
    Ok(StatusCode::NO_CONTENT)
}

async fn checkmk(
    State(a): Shared,
    Extension(m): Extension<Arc<Monitor>>,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let given = headers.get(header::AUTHORIZATION);
    let given = given.and_then(|v| v.to_str().ok()?.strip_prefix("Bearer "));
    let known = match given {
        Some(token) => a.auth.is_watcher(token.trim().to_owned()).await?,
        None => false,
    };
    if !known {
        let text = "Dafür braucht es einen gültigen Schlüssel für die Überwachung.";
        return Err(ApiError::new(StatusCode::UNAUTHORIZED, text));
    }
    let backup = state::last_backup(&state::path()).map(|at| now().saturating_sub(at));
    let second = match a.offsite.get() {
        Some(offsite) => offsite.age().await?,
        None => None,
    };
    let mut text = report(m.health().await?, backup, second, a.auth.failures());
    if let Some(news) = a.news.get() {
        text.push_str(&update(news.view().await?.on, news.newer()));
    }
    let kind = "text/plain; charset=utf-8";
    Ok(([(header::CONTENT_TYPE, kind)], text))
}

/// Im Namen eines Dienstes erlaubt Checkmk nicht alles, und Anfuehrungszeichen beenden ihn.
fn service(name: &str) -> String {
    let clean = |c: char| match c {
        c if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.') => c,
        _ => '_',
    };
    let name: String = name.chars().map(clean).collect();
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Jede Pruefung ist genau eine Zeile. Ein Umbruch koennte eine zweite vortaeuschen.
fn line(text: &str) -> String {
    let text = text
        .chars()
        .map(|c| if c.is_control() || c == '\\' { ' ' } else { c });
    text.take(MAX_TEXT).collect()
}

/// Der Dienst fehlt, wenn niemand nach neuen Fassungen suchen soll.
fn update(on: bool, newer: Option<String>) -> String {
    match newer {
        _ if !on => String::new(),
        Some(newer) => format!("1 \"Discord BMI Update\" - Version {newer} ist erschienen\n"),
        None => "0 \"Discord BMI Update\" - Keine neuere Version bekannt\n".into(),
    }
}

/// `second`: Alter der Sicherung am zweiten Ort, wenn es einen gibt.
fn report(bots: Vec<Health>, backup: Option<u64>, second: Option<u64>, failures: usize) -> String {
    let wanted = bots.iter().filter(|bot| bot.wanted).count();
    let online = bots.iter().filter(|bot| bot.wanted && bot.online).count();
    let mut out = String::from("<<<local:sep(0)>>>\n");
    let version = env!("CARGO_PKG_VERSION");
    let _ = writeln!(
        out,
        "0 \"Discord BMI\" bots_online={online}|bots_wanted={wanted} \
         Version {version}, {online} von {wanted} Bots online"
    );
    let _ = match backup {
        Some(age) => writeln!(
            out,
            "P \"Discord BMI Backup\" backup_age={age};{};{} Letzte Sicherung vor {} Stunden",
            BACKUP.0,
            BACKUP.1,
            age / 3600
        ),
        None => writeln!(
            out,
            "1 \"Discord BMI Backup\" - Es gibt noch keine Sicherung"
        ),
    };
    if let Some(age) = second {
        let _ = writeln!(
            out,
            "P \"Discord BMI Offsite Backup\" backup_age={age};{};{} \
             Letzte Sicherung am zweiten Ort vor {} Stunden",
            BACKUP.0,
            BACKUP.1,
            age / 3600
        );
    }
    let _ = writeln!(
        out,
        "P \"Discord BMI Login\" failed_logins={failures};{};{} \
         {failures} falsche Passwörter in der letzten Stunde",
        FAILURES.0, FAILURES.1
    );
    let mut names = HashSet::new();
    for bot in bots {
        let mut name = service(&bot.name);
        if name.is_empty() || !names.insert(name.clone()) {
            // Zwei Dienste duerfen nicht gleich heissen.
            name = format!(
                "{name} {}",
                service(&bot.id).chars().take(8).collect::<String>()
            );
            names.insert(name.clone());
        }
        let long = bot.down.is_some_and(|down| down >= SHORT);
        let (state, text) = match (bot.wanted, bot.online) {
            (false, _) => (0, "Absichtlich gestoppt".to_owned()),
            (true, true) => (0, "Online".to_owned()),
            (true, false) if !long => (1, "Verbindet sich".to_owned()),
            (true, false) => {
                let minutes = bot.down.unwrap_or(0) / 60;
                let why = bot.error.as_deref().unwrap_or("Grund unbekannt");
                (2, format!("Seit {minutes} Minuten nicht erreichbar: {why}"))
            }
        };
        let values = match bot.uptime {
            Some(uptime) => format!("availability={uptime};;;0;100"),
            None => "-".into(),
        };
        let _ = writeln!(
            out,
            "{state} \"Discord Bot {}\" {values} {}",
            name.trim(),
            line(&text)
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bot(name: &str, online: bool, down: Option<i64>) -> Health {
        Health {
            id: "1234567890".into(),
            name: name.into(),
            wanted: true,
            online,
            error: Some("Netz weg\n2 \"Falsch\" - x".into()),
            down,
            uptime: Some(99.5),
        }
    }

    #[test]
    fn every_check_is_one_valid_line() {
        let mut stopped = bot("Aus", false, None);
        stopped.wanted = false;
        stopped.uptime = None;
        let bots = vec![
            bot("Nova", true, None),
            bot("Nova", false, Some(600)),
            bot("B\"ö\n2 \"x\" - ;=|", false, Some(5)),
            stopped,
        ];
        let text = report(bots, Some(7200), Some(3600), 3);
        let lines: Vec<_> = text.lines().collect();
        assert_eq!(lines[0], "<<<local:sep(0)>>>");
        assert_eq!(
            lines[1..],
            [
                &*format!(
                    "0 \"Discord BMI\" bots_online=1|bots_wanted=3 Version {}, 1 von 3 Bots online",
                    env!("CARGO_PKG_VERSION")
                ),
                "P \"Discord BMI Backup\" backup_age=7200;93600;180000 Letzte Sicherung vor 2 Stunden",
                "P \"Discord BMI Offsite Backup\" backup_age=3600;93600;180000 Letzte Sicherung am zweiten Ort vor 1 Stunden",
                "P \"Discord BMI Login\" failed_logins=3;20;100 3 falsche Passwörter in der letzten Stunde",
                "0 \"Discord Bot Nova\" availability=99.5;;;0;100 Online",
                "2 \"Discord Bot Nova 12345678\" availability=99.5;;;0;100 Seit 10 Minuten nicht erreichbar: Netz weg 2 \"Falsch\" - x",
                "1 \"Discord Bot B_ö_2 _x_ - ___\" availability=99.5;;;0;100 Verbindet sich",
                "0 \"Discord Bot Aus\" - Absichtlich gestoppt",
            ]
        );

        assert_eq!(update(false, Some("9.0.0".into())), "");
        for (newer, state) in [(None, "0 "), (Some("9.0.0".into()), "1 ")] {
            let text = update(true, newer);
            assert!(text.starts_with(state) && text.ends_with('\n'), "{text}");
        }
        let empty = report(vec![], None, None, 0);
        assert!(empty.contains("1 \"Discord BMI Backup\" - ") && !empty.contains("Offsite"));
    }
}
