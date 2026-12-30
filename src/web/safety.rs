//! Verwaltung → System: welche Fassung laeuft und was vor dem Betrieb im Internet noch fehlt.
//! Der Weg steht in keiner Liste von `login`, also laesst `login::require` nur Admins durch.

use std::sync::Arc;

use axum::{
    extract::{rejection::JsonRejection, State},
    http::StatusCode,
    routing::get,
    Extension, Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};

use super::{center, parse, Access, ApiError, ApiResult, Bots};
use crate::{
    auth::Who,
    discord::{
        checkup::{Finding, State as Grade},
        kit::now,
        tools,
    },
    release::{self, News},
    state, system,
};

const HOUR: u64 = 3600;
const DAY: u64 = 24 * HOUR;
/// Aeltere Fassungen von yt-dlp scheitern oft, weil sich YouTube und andere aendern.
const OLD_TOOL: u64 = 60;
/// Falsche Passwoerter in einer Stunde.
const GUESSES: usize = 20;

type Shared = State<Arc<Access>>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Turn {
    on: bool,
}

pub fn routes(access: Arc<Access>) -> Router {
    Router::new()
        .route("/api/safety", get(show).post(look).put(turn))
        // Den darf jedes Konto lesen.
        .route("/api/version", get(version))
        .with_state(access)
}

fn news(a: &Access) -> ApiResult<Arc<News>> {
    let missing = || {
        let text = "Nach neuen Versionen lässt sich hier nicht sehen.";
        ApiError::new(StatusCode::SERVICE_UNAVAILABLE, text)
    };
    a.news.get().cloned().ok_or_else(missing)
}

async fn show(State(a): Shared, Extension(bots): Extension<Bots>) -> ApiResult<Json<Value>> {
    let release = match a.news.get() {
        Some(news) => Some(news.view().await?),
        None => None,
    };
    let checks = checks(&a, &bots).await?;
    Ok(Json(json!({ "release": release, "checks": checks })))
}

/// Der Sicherheitscheck, das Dringendste zuerst.
pub(super) async fn checks(a: &Access, bots: &Bots) -> ApiResult<Vec<Finding>> {
    Ok(judge(&gather(a, bots).await?))
}

/// Was hier laeuft und was sich geaendert hat. Ob es ein Update gibt, sehen nur Admins.
async fn version(State(a): Shared, Extension(who): Extension<Who>) -> ApiResult<Json<Value>> {
    let release = match a.news.get().filter(|_| who.admin) {
        Some(news) => Some(news.view().await?),
        None => None,
    };
    let changes = release::changes();
    Ok(Json(
        json!({ "own": release::OWN, "release": release, "changes": changes }),
    ))
}

async fn look(State(a): Shared) -> ApiResult<StatusCode> {
    match news(&a)?.look().await? {
        true => Ok(StatusCode::NO_CONTENT),
        false => {
            let text = "GitHub antwortet gerade nicht. Versuche es später noch einmal.";
            Err(ApiError::new(StatusCode::BAD_GATEWAY, text))
        }
    }
}

async fn turn(
    State(a): Shared,
    Extension(who): Extension<Who>,
    body: Result<Json<Turn>, JsonRejection>,
) -> ApiResult<StatusCode> {
    let on = parse(body)?.on;
    news(&a)?.turn(on).await?;
    let what = match on {
        true => "Suche nach neuen Versionen eingeschaltet",
        false => "Suche nach neuen Versionen ausgeschaltet",
    };
    a.auth.log(&who, "", what).await;
    Ok(StatusCode::NO_CONTENT)
}

/// Alles, wonach sich die Liste richtet.
#[derive(Clone, Debug, Default)]
struct Facts {
    /// Von aussen erreichbar.
    outside: bool,
    /// Warum der eingestellte Zugang gerade nicht geht.
    door: Option<String>,
    /// Sekunden, bis das eigene Zertifikat ablaeuft.
    certificate: Option<i64>,
    /// Admins ohne zweiten Faktor.
    weak: Vec<String>,
    mailer: bool,
    /// Alter der Sicherungen in Sekunden.
    backup: Option<u64>,
    second: Option<u64>,
    imprint: bool,
    privacy: bool,
    /// Discord-Gaeste ohne Zwei-Faktor-Anmeldung kommen herein.
    guests: bool,
    guesses: usize,
    disk: Option<system::Space>,
    /// `None`: Es gibt keine Datei, etwa in Tests.
    database: Option<state::Health>,
    /// Das Programm laeuft als Root.
    root: bool,
    /// `None`: Kein Bot spielt Musik.
    music: Option<tools::Tools>,
    newer: Option<String>,
}

async fn gather(a: &Access, bots: &Bots) -> ApiResult<Facts> {
    let (mut door, mut certificate) = (None, None);
    if let Some(open) = a.door.get() {
        let view = open.view().await?;
        door = view.problem;
        let used = a.own().is_some() && view.mode == crate::door::Mode::Own;
        let until = view.certificate.filter(|_| used).map(|c| c.until);
        certificate = until.map(|until| until - now() as i64);
    }
    let second = match a.offsite.get() {
        Some(offsite) => offsite.age().await?,
        None => None,
    };
    let texts = a.texts().await?;
    let all = bots.list().await;
    let plays = all.iter().any(|b| b.modules.iter().any(|m| m == "music"));
    Ok(Facts {
        outside: a.own().is_some(),
        door,
        certificate,
        weak: a.auth.weak_admins().await?,
        mailer: a.auth.mailer().await?.is_some(),
        backup: state::last_backup(&state::path()).map(|at| now().saturating_sub(at)),
        second,
        imprint: !texts.imprint.is_empty(),
        privacy: !texts.privacy.is_empty(),
        guests: a.auth.discord().await?.is_some_and(|app| !app.second),
        guesses: a.auth.failures(),
        disk: system::load().and_then(|load| load.disk),
        database: center::measured(tools::FRESH).await.database,
        root: system::is_root(),
        music: match plays {
            true => Some(tools::tools(tools::FRESH).await),
            false => None,
        },
        newer: a.news.get().and_then(|news| news.newer()),
    })
}

/// Das Dringendste zuerst.
fn judge(f: &Facts) -> Vec<Finding> {
    let mut all = vec![];
    let mut add = |state, title: &str, text: String, help| {
        all.push(Finding {
            state,
            title: title.into(),
            text,
            help,
        });
    };
    // Was nur im Internet gefaehrlich ist, ist sonst nur ein Hinweis.
    let risky = if f.outside { Grade::Bad } else { Grade::Note };

    match (&f.door, f.outside) {
        (Some(why), _) => add(Grade::Bad, "Zugang von außen", why.clone(), Some("door")),
        (None, true) => add(
            Grade::Good,
            "Zugang von außen",
            "Das Dashboard ist über HTTPS erreichbar.".into(),
            None,
        ),
        (None, false) => add(
            Grade::Good,
            "Zugang von außen",
            "Das Dashboard ist nur auf diesem Gerät erreichbar.".into(),
            None,
        ),
    }
    if let Some(left) = f.certificate {
        let days = left / DAY as i64;
        let (state, text) = match days {
            _ if left <= 0 => (
                Grade::Bad,
                "Es ist abgelaufen. Browser warnen vor der Seite.".into(),
            ),
            0..=6 => (
                Grade::Bad,
                format!("Es läuft in {} ab.", counted(days, "Tag", "Tagen")),
            ),
            7..=20 => (Grade::Note, format!("Es läuft in {days} Tagen ab.")),
            _ => (Grade::Good, format!("Es gilt noch {days} Tage.")),
        };
        add(
            state,
            "Zertifikat",
            text,
            (state != Grade::Good).then_some("door"),
        );
    }
    match f.weak.is_empty() {
        true => add(
            Grade::Good,
            "Zweiter Faktor",
            "Alle Admins haben einen Passkey oder die Authenticator-App.".into(),
            None,
        ),
        false => add(
            risky,
            "Zweiter Faktor",
            format!(
                "Ohne Passkey oder Authenticator-App: {}. Wer das Passwort errät, übernimmt damit alle Bots.",
                f.weak.join(", ")
            ),
            Some("accounts"),
        ),
    }
    if let Some(newer) = f.newer.as_deref() {
        add(
            Grade::Note,
            "Version",
            format!(
                "Version {newer} ist erschienen, hier läuft {}.",
                release::OWN
            ),
            None,
        );
    }
    match f.backup {
        Some(age) if age < 26 * HOUR => add(
            Grade::Good,
            "Sicherung auf dem Server",
            format!(
                "Die letzte ist {} alt.",
                counted((age / HOUR) as i64, "Stunde", "Stunden")
            ),
            None,
        ),
        Some(age) => add(
            Grade::Bad,
            "Sicherung auf dem Server",
            format!(
                "Die letzte ist {} alt. Sieh im Protokoll nach, warum keine neue entsteht.",
                counted((age / DAY).max(1) as i64, "Tag", "Tage")
            ),
            None,
        ),
        None => add(
            Grade::Note,
            "Sicherung auf dem Server",
            "Es gibt noch keine. Die erste entsteht kurz nach dem Start von selbst.".into(),
            None,
        ),
    }
    match f.second {
        Some(age) if age < 50 * HOUR => add(
            Grade::Good,
            "Sicherung an einem zweiten Ort",
            "Eine verschlüsselte Kopie liegt außerhalb dieses Servers.".into(),
            None,
        ),
        Some(age) => add(
            Grade::Bad,
            "Sicherung an einem zweiten Ort",
            format!("Seit {} Tagen kam dort nichts Neues an.", age / DAY),
            Some("offsite"),
        ),
        None => add(
            Grade::Note,
            "Sicherung an einem zweiten Ort",
            "Geht dieser Server kaputt, sind auch seine Sicherungen weg.".into(),
            Some("offsite"),
        ),
    }
    if let Some(disk) = f.disk.filter(|disk| disk.total > 0) {
        let free = disk.total.saturating_sub(disk.used);
        let percent = free * 100 / disk.total;
        let left = format!("Frei sind {} GB, das sind {percent} %.", free >> 30);
        match (percent, free >> 30) {
            (_, 0) => add(
                Grade::Bad,
                "Speicherplatz",
                "Weniger als 1 GB ist frei. Ohne Platz lassen sich Änderungen nicht speichern."
                    .into(),
                None,
            ),
            (0..=9, 1..=19) => add(Grade::Note, "Speicherplatz", left, None),
            _ => add(Grade::Good, "Speicherplatz", left, None),
        }
    }
    if let Some(database) = &f.database {
        let (state, text) = match (database.intact, database.aside) {
            (Some(false), _) => (
                Grade::Bad,
                "Sie ist beschädigt. Prüfe deine Sicherungen. Beim nächsten Start versucht das Programm, die neueste brauchbare Sicherung zurückzuholen.",
            ),
            (_, 1..) => (
                Grade::Note,
                "Neben ihr liegt eine ältere, als defekt markierte Datenbank. Prüfe, ob deine Daten vollständig sind, und bewahre die alte Datei bis dahin auf.",
            ),
            (Some(true), _) => (Grade::Good, "Sie ist geprüft und in Ordnung."),
            (None, _) => (
                Grade::Note,
                "Die Prüfung konnte nicht abgeschlossen werden. Prüfe den Speicherplatz und versuche es später erneut.",
            ),
        };
        add(state, "Datenbank", text.into(), None);
    }
    match f.mailer {
        true => add(
            Grade::Good,
            "Warnungen per Mail",
            "Der Mailserver ist eingerichtet.".into(),
            None,
        ),
        false => add(
            Grade::Note,
            "Warnungen per Mail",
            "Ohne Mailserver erfährst du nichts von neuen Geräten, Rateversuchen und Ausfällen."
                .into(),
            Some("mailer"),
        ),
    }
    if f.outside {
        let missing: Vec<_> = [
            (f.imprint, "das Impressum"),
            (f.privacy, "die Datenschutzerklärung"),
        ]
        .into_iter()
        .filter_map(|(there, name)| (!there).then_some(name))
        .collect();
        match missing.is_empty() {
            true => add(
                Grade::Good,
                "Impressum und Datenschutz",
                "Beide Texte sind hinterlegt.".into(),
                None,
            ),
            false => add(
                Grade::Bad,
                "Impressum und Datenschutz",
                format!("Es fehlt noch {}.", missing.join(" und ")),
                Some("legal"),
            ),
        }
    }
    if f.guests {
        add(
            Grade::Note,
            "Anmeldung mit Discord",
            "Auch Discord-Konten ohne Zwei-Faktor-Anmeldung kommen herein.".into(),
            Some("discord"),
        );
    }
    if f.guesses >= GUESSES {
        add(
            Grade::Note,
            "Falsche Passwörter",
            format!(
                "{} in der letzten Stunde. Jemand probiert vielleicht Passwörter durch.",
                f.guesses
            ),
            Some("entries"),
        );
    }
    if f.root {
        add(
            Grade::Bad,
            "Rechte des Programms",
            "Es läuft als Root. Nimm install.sh oder den Container, beide geben ihm ein eigenes Konto.".into(),
            None,
        );
    }
    if let Some(tools) = &f.music {
        let (state, text) = tools.judge(now() / DAY, OLD_TOOL);
        add(state, "Werkzeuge für Musik", text, None);
    }
    all.sort_by_key(|found| match found.state {
        Grade::Bad => 0,
        Grade::Note => 1,
        Grade::Good => 2,
    });
    all
}

fn counted(count: i64, one: &str, many: &str) -> String {
    match count {
        0 => format!(
            "weniger als {} {one}",
            if one == "Tag" { "ein" } else { "eine" }
        ),
        1 => format!("1 {one}"),
        _ => format!("{count} {many}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grade(f: &Facts, title: &str) -> Option<Grade> {
        let all = judge(f);
        all.iter().find(|x| x.title == title).map(|x| x.state)
    }

    #[test]
    fn a_public_server_is_judged_more_strictly() {
        let mut f = Facts {
            weak: vec!["Chef".into()],
            ..Facts::default()
        };
        assert_eq!(grade(&f, "Zweiter Faktor"), Some(Grade::Note));
        assert_eq!(grade(&f, "Impressum und Datenschutz"), None);
        f.outside = true;
        assert_eq!(grade(&f, "Zweiter Faktor"), Some(Grade::Bad));
        assert_eq!(grade(&f, "Impressum und Datenschutz"), Some(Grade::Bad));
        assert_eq!(judge(&f)[0].state, Grade::Bad);
        (f.weak, f.imprint, f.privacy) = (vec![], true, true);
        assert_eq!(grade(&f, "Zweiter Faktor"), Some(Grade::Good));
        assert_eq!(grade(&f, "Impressum und Datenschutz"), Some(Grade::Good));
    }

    #[test]
    fn a_broken_database_comes_first() {
        let with = |intact, aside| Facts {
            database: Some(state::Health {
                intact,
                aside,
                ..Default::default()
            }),
            ..Facts::default()
        };
        assert_eq!(grade(&Facts::default(), "Datenbank"), None);
        for (intact, aside, expected) in [
            (Some(true), 0, Grade::Good),
            (None, 0, Grade::Note),
            (Some(true), 1, Grade::Note),
            (Some(false), 1, Grade::Bad),
        ] {
            assert_eq!(grade(&with(intact, aside), "Datenbank"), Some(expected));
        }
        assert_eq!(judge(&with(Some(false), 0))[0].title, "Datenbank");
    }

    #[test]
    fn old_backups_certificates_and_full_disks_stand_out() {
        let day = DAY as i64;
        for (left, expected) in [
            (-1, Grade::Bad),
            (day / 2, Grade::Bad),
            (6 * day, Grade::Bad),
            (10 * day, Grade::Note),
            (80 * day, Grade::Good),
        ] {
            let f = Facts {
                certificate: Some(left),
                ..Facts::default()
            };
            assert_eq!(grade(&f, "Zertifikat"), Some(expected), "{left}");
        }
        for (age, expected) in [
            (None, Grade::Note),
            (Some(HOUR), Grade::Good),
            (Some(3 * DAY), Grade::Bad),
        ] {
            let f = Facts {
                backup: age,
                second: age,
                ..Facts::default()
            };
            assert_eq!(grade(&f, "Sicherung auf dem Server"), Some(expected));
            assert_eq!(grade(&f, "Sicherung an einem zweiten Ort"), Some(expected));
        }
        let gb = 1 << 30;
        for (free, total, expected) in [
            (0, 100, Grade::Bad),
            (5, 100, Grade::Note),
            (50, 100, Grade::Good),
            (100, 4000, Grade::Good),
        ] {
            let disk = system::Space {
                used: (total - free) * gb,
                total: total * gb,
            };
            let f = Facts {
                disk: Some(disk),
                ..Facts::default()
            };
            assert_eq!(grade(&f, "Speicherplatz"), Some(expected), "{free}");
        }
    }
}
