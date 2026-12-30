//! Systemcenter unter Verwaltung → System: Versionen, Datenbank, Speicher, Sicherungen, der Zustand
//! aller Bots und ein Bericht zum Weitergeben.
//!
//! Die Wege stehen in keiner Liste von `login`, also laesst `login::require` nur Admins durch.
//! Der Bericht entsteht nur aus Zahlen und festen Begriffen. Freie Texte, also auch Meldungen von
//! Discord, kommen nicht hinein: Darin koennten Namen, Adressen oder IDs stehen.

use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use axum::{extract::State, routing::get, Extension, Json, Router};
use serde::Serialize;
use serde_json::{json, Value};

use super::{safety, Access, ApiResult, Bots};
use crate::{
    discord::{
        checkup::{Finding, State as Grade},
        kit::{self, now},
        tools::{self, Tools},
    },
    journal::{self, Level},
    manager::{BotView, Status, Wanted, MODULES},
    offsite, release,
    state::{self, Health},
    system::{self, Load},
};

/// Auf Knopfdruck misst der Server neu, aber nicht bei jedem Klick.
const AGAIN: Duration = Duration::from_secs(30);
/// So lange darf die Pruefung der Datenbank dauern.
const PATIENCE: Duration = Duration::from_secs(20);
/// Einen groesseren Musikordner zaehlt das Programm nicht aus.
const MAX_FILES: usize = 50_000;
/// Darueber faellt die Laufzeit zu Discord auf, in Millisekunden.
const SLOW: u64 = 400;
/// So viele verschiedene Meldungen nennt ein Bericht.
const MAX_NOTES: usize = 200;
const DAY: u64 = 86_400;

type Shared = State<Arc<Access>>;

pub fn routes(access: Arc<Access>) -> Router {
    Router::new()
        .route("/api/center", get(show).post(again))
        .route("/api/center/report", get(report))
        .with_state(access)
}

async fn show(State(a): Shared, Extension(bots): Extension<Bots>) -> ApiResult<Json<Value>> {
    Ok(Json(view(&look(&a, &bots, tools::FRESH).await?)))
}

async fn again(State(a): Shared, Extension(bots): Extension<Bots>) -> ApiResult<Json<Value>> {
    Ok(Json(view(&look(&a, &bots, AGAIN).await?)))
}

async fn report(State(a): Shared, Extension(bots): Extension<Bots>) -> ApiResult<Json<Value>> {
    let seen = look(&a, &bots, tools::FRESH).await?;
    let checks = safety::checks(&a, &bots).await?;
    let mut notes = bots.notes(None, Wanted::Trouble).await;
    let program = journal::program().entries().into_iter();
    let program = program.filter(|entry| entry.level >= Level::Warn);
    notes.extend(program.map(|entry| json!(entry)));
    let newer = a.news.get().and_then(|news| news.newer());
    Ok(Json(anonymous(
        &seen,
        &checks,
        &notes,
        newer.as_deref(),
        now(),
    )))
}

/// Was sich nur mit Arbeit fuer die Platte herausfinden laesst.
#[derive(Clone, Debug, Default)]
pub(super) struct Measured {
    /// Sekunden seit 1970.
    at: u64,
    pub database: Option<Health>,
    /// Groesse des Musikordners. `None`: Es sind zu viele Dateien.
    music: Option<u64>,
}

/// Misst neu, wenn das Ergebnis aelter als `fresh` ist, immer nur einmal zugleich.
pub(super) async fn measured(fresh: Duration) -> Measured {
    static KNOWN: tokio::sync::Mutex<Option<(Instant, Measured)>> =
        tokio::sync::Mutex::const_new(None);
    let work = async move {
        let mut known = KNOWN.lock().await;
        if let Some((_, found)) = known.as_ref().filter(|(at, _)| at.elapsed() < fresh) {
            return found.clone();
        }
        let measure = || Measured {
            at: now(),
            database: state::health(&state::path(), PATIENCE),
            music: weight(tools::music_folder(), MAX_FILES),
        };
        let found = tokio::task::spawn_blocking(measure).await;
        let found = found.unwrap_or_default();
        *known = Some((Instant::now(), found.clone()));
        found
    };
    // Schliesst jemand die Seite, laeuft die Messung trotzdem zu Ende und sperrt so lange.
    tokio::spawn(work).await.unwrap_or_default()
}

/// Bytes aller Dateien darin. Verknuepfungen verfolgt es nicht.
fn weight(folder: PathBuf, most: usize) -> Option<u64> {
    let (mut open, mut sum, mut seen) = (vec![folder], 0u64, 0);
    while let Some(folder) = open.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            seen += 1;
            if seen > most {
                return None;
            }
            let Ok(found) = entry.metadata() else {
                continue;
            };
            match found.is_dir() {
                true => open.push(entry.path()),
                false => sum = sum.saturating_add(found.len()),
            }
        }
    }
    Some(sum)
}

/// Alles, woraus die Anzeige und der Bericht entstehen.
struct Seen {
    measured: Measured,
    tools: Tools,
    bots: Vec<BotView>,
    /// Letzte Sicherung auf dem Server, Sekunden seit 1970.
    backup: Option<u64>,
    second: Option<offsite::View>,
    load: Option<Load>,
    /// Laufende und alle Arbeiter. `None`: Alles laeuft in einem Prozess.
    processes: Option<(usize, usize)>,
}

async fn look(a: &Access, bots: &Bots, fresh: Duration) -> ApiResult<Seen> {
    let second = match a.offsite.get() {
        Some(offsite) => Some(offsite.view().await?),
        None => None,
    };
    let (measured, tools, all) = tokio::join!(measured(fresh), tools::tools(fresh), bots.list());
    let file: &Path = &state::path();
    Ok(Seen {
        measured,
        tools,
        bots: all,
        backup: state::last_backup(file),
        second,
        load: system::load(),
        processes: match bots {
            Bots::One(_) => None,
            Bots::Many(fleet) => {
                let all = fleet.processes();
                Some((all.iter().flatten().count(), all.len()))
            }
        },
    })
}

/// Was an einem Bot auffaellt.
#[derive(Clone, Debug, PartialEq, Serialize)]
struct Flaw {
    bot: String,
    name: String,
    state: Grade,
    /// Fester Begriff fuer den Bericht.
    code: &'static str,
    text: String,
    /// Was dagegen hilft, wie bei „Bot prüfen“.
    help: Option<&'static str>,
}

/// Das Dringendste zuerst.
fn flaws(bots: &[BotView]) -> Vec<Flaw> {
    let mut apps: HashMap<&str, usize> = HashMap::new();
    for id in bots.iter().filter_map(|bot| bot.application_id.as_deref()) {
        *apps.entry(id).or_default() += 1;
    }
    let mut all = vec![];
    for bot in bots {
        let mut add = |state, code, text: String, help| {
            all.push(Flaw {
                bot: bot.id.clone(),
                name: bot.name.clone(),
                state,
                code,
                text,
                help,
            });
        };
        if !bot.has_token {
            let text = "Es ist noch kein Token hinterlegt, der Bot kann nicht starten.";
            add(Grade::Note, "no-token", text.into(), Some("token"));
            continue;
        }
        let failed = bot.status == Status::Error;
        if let Some(error) = &bot.error {
            let state = if failed { Grade::Bad } else { Grade::Note };
            let help = match kind(error) {
                "token" => Some("token"),
                "intents" => Some("portal"),
                _ if failed => Some("start"),
                _ => None,
            };
            add(state, kind(error), error.clone(), help);
        } else if failed {
            let text = "Der Bot ist angehalten und startet nicht von selbst.";
            add(Grade::Bad, "halted", text.into(), Some("start"));
        } else if bot.status == Status::Reconnecting {
            let text = "Der Bot verbindet sich gerade neu mit Discord.";
            add(Grade::Note, "reconnecting", text.into(), None);
        }
        let twin = bot.application_id.as_deref().and_then(|id| apps.get(id));
        if twin.is_some_and(|count| *count > 1) {
            let text = "Ein anderer Bot hier gehört zur selben Discord-Anwendung. Beide überschreiben sich gegenseitig die Befehle.";
            add(Grade::Bad, "same-application", text.into(), Some("token"));
        }
        if bot.modules.is_empty() {
            let text = "Es ist kein Modul aktiv, der Bot hat keine Befehle.";
            add(Grade::Note, "no-modules", text.into(), Some("modules"));
        }
        if bot.modules.iter().any(|m| m == "ai") && !bot.has_ai_key {
            let text = "Der KI-Chat ist an, aber es fehlt der API-Schlüssel.";
            add(Grade::Note, "no-ai-key", text.into(), Some("ai"));
        }
        if bot.status != Status::Online {
            continue;
        }
        let gone = bot.servers.iter().filter(|s| !s.available).count();
        if bot.guilds == Some(0) {
            let text = "Der Bot ist online, aber auf keinem Server.";
            add(Grade::Note, "no-servers", text.into(), Some("map"));
        } else if gone > 0 {
            let text = format!("Discord meldet {gone} Server des Bots als nicht erreichbar.");
            add(Grade::Note, "servers-away", text, Some("map"));
        }
        if let Some(took) = bot.pulse.and_then(|p| p.latency).filter(|ms| *ms > SLOW) {
            let text = format!("Discord antwortet langsam, gerade in {took} ms.");
            add(Grade::Note, "slow", text, None);
        }
    }
    all.sort_by_key(|flaw| flaw.state != Grade::Bad);
    all
}

/// Ordnet eine Meldung einem festen Begriff zu. Nur der kommt in den Bericht.
fn kind(text: &str) -> &'static str {
    const KINDS: [(&str, &[&str]); 12] = [
        ("intents", &["intent"]),
        ("source", &["yt-dlp", "youtube", "cookie"]),
        ("ffmpeg", &["ffmpeg"]),
        ("ai", &["ki-chat", "api-schlüssel"]),
        ("token", &["token"]),
        (
            "rights",
            &["recht", "code 50013", "code 50001", "rolle steht"],
        ),
        ("backup", &["sicherung", "zweiten ort"]),
        ("database", &["datenbank", "speichern", "gespeichert"]),
        ("mail", &["mailserver", "nachricht ging nicht"]),
        ("certificate", &["zertifikat", "https"]),
        ("password", &["passwort", "passkey"]),
        (
            "connection",
            &[
                "erreichbar",
                "antwortet",
                "verbind",
                "gateway",
                "unterbrochen",
            ],
        ),
    ];
    let text = text.to_lowercase();
    let mut all = KINDS.iter();
    let found = all.find(|(_, words)| words.iter().any(|word| text.contains(*word)));
    found.map_or("other", |(name, _)| *name)
}

/// Nur bekannte Fehler bei den Rechten, keine beliebigen Zahlen aus Meldungen.
fn code(text: &str) -> Option<u32> {
    match text.split_once("(Code ")?.1.split_once(')')?.0 {
        "50001" => Some(50001),
        "50013" => Some(50013),
        _ => None,
    }
}

fn view(seen: &Seen) -> Value {
    let load = seen.load.as_ref();
    let flaws = flaws(&seen.bots);
    json!({
        "at": seen.measured.at,
        "program": {
            "version": release::OWN,
            "setup": release::setup(),
            "system": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "running": load.map(|l| l.running),
            "memory": load.and_then(|l| l.program.memory),
            "processes": seen.processes.map(|(ready, all)| json!({ "ready": ready, "all": all })),
        },
        "tools": {
            "ffmpeg": seen.tools.ffmpeg,
            "ytdlp": seen.tools.ytdlp,
            "age": seen.tools.age(now() / DAY),
        },
        "database": seen.measured.database,
        "storage": {
            "disk": load.and_then(|l| l.disk),
            "memory": load.and_then(|l| l.memory),
            "music": seen.measured.music,
        },
        "backup": {
            "last": seen.backup,
            // Adresse und Name des Ziels braucht hier niemand.
            "second": seen.second.as_ref().map(|s| json!({
                "on": s.on,
                "done": s.done,
                "failed": s.error.is_some(),
            })),
        },
        "bots": counts(&seen.bots),
        "flaws": flaws,
    })
}

fn counts(bots: &[BotView]) -> Value {
    let of = |status| {
        let with = bots.iter().filter(|bot| bot.has_token);
        with.filter(|bot| bot.status == status).count()
    };
    json!({
        "all": bots.len(),
        "drafts": bots.iter().filter(|bot| !bot.has_token).count(),
        "online": of(Status::Online),
        "starting": of(Status::Starting),
        "reconnecting": of(Status::Reconnecting),
        "stopped": of(Status::Stopped),
        "error": of(Status::Error),
        "servers": bots.iter().filter_map(|bot| bot.guilds).sum::<usize>(),
    })
}

fn megabytes(bytes: u64) -> u64 {
    bytes.div_ceil(1 << 20)
}

/// Nur die Nummer. Dahinter steht bei FFmpeg oft, wer es gebaut hat.
fn short(version: &str) -> &str {
    let end = version.find(|c: char| !c.is_ascii_digit() && c != '.');
    match &version[..end.unwrap_or(version.len())] {
        "" => "unbekannt",
        number => number,
    }
}

fn day(at: u64) -> String {
    let (day, month, year) = kit::date((at / DAY) as i64);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Der Bericht zum Weitergeben. Bots stehen darin als Nummer, siehe oben.
fn anonymous(
    seen: &Seen,
    checks: &[Finding],
    notes: &[Value],
    newer: Option<&str>,
    now: u64,
) -> Value {
    let hours = |at: u64| now.saturating_sub(at) / 3600;
    let load = seen.load.as_ref();
    let space = |space: system::Space| json!({ "used_mb": megabytes(space.used), "total_mb": megabytes(space.total) });
    let database = seen.measured.database.as_ref();
    let all = flaws(&seen.bots);
    let bots = seen.bots.iter().enumerate().map(|(n, bot)| {
        let known = bot.modules.iter().map(String::as_str);
        let known: Vec<_> = known.filter(|m| MODULES.contains(m)).collect();
        let own = all.iter().filter(|flaw| flaw.bot == bot.id);
        json!({
            "bot": n + 1,
            "status": bot.status,
            "modules": known,
            "token": bot.has_token,
            "ai_key": bot.has_ai_key,
            "servers": bot.guilds,
            "latency_ms": bot.pulse.and_then(|p| p.latency),
            "commands": bot.pulse.map(|p| p.tally.commands),
            "trouble": bot.pulse.map(|p| p.tally.trouble),
            "problems": own.map(|flaw| flaw.code).collect::<Vec<_>>(),
        })
    });
    json!({
        "report": "discord-bmi",
        "format": 1,
        "day": day(now),
        "program": {
            "version": release::OWN,
            "newer": newer,
            "setup": release::setup(),
            "system": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "running_hours": load.map(|l| l.running / 3600),
            "processes": seen.processes.map(|(ready, all)| json!({ "ready": ready, "all": all })),
        },
        "tools": {
            "ffmpeg": seen.tools.ffmpeg.as_deref().map(short),
            "ytdlp": seen.tools.ytdlp.as_deref().map(short),
            "ytdlp_age_days": seen.tools.age(now / DAY),
        },
        "database": database.map(|d| json!({
            "intact": d.intact,
            "format": d.format,
            "size_mb": megabytes(d.size),
            "spare_mb": megabytes(d.spare),
            "aside": d.aside,
        })),
        "storage": {
            "disk": load.and_then(|l| l.disk).map(space),
            "memory": load.and_then(|l| l.memory).map(space),
            "program_mb": load.and_then(|l| l.program.memory).map(megabytes),
            "music_mb": seen.measured.music.map(megabytes),
            "cpu_percent": load.and_then(|l| l.cpu),
        },
        "backup": {
            "copies": database.map(|d| d.backups),
            "size_mb": database.map(|d| megabytes(d.backup_size)),
            "last_hours": seen.backup.map(hours),
            "second": seen.second.as_ref().map(|s| json!({
                "on": s.on,
                "last_hours": s.done.map(hours),
                "failed": s.error.is_some(),
            })),
        },
        // Die Titel sind fest, in den Texten stehen Namen von Admins.
        "checks": checks.iter().map(|c| json!({ "check": c.title, "state": c.state })).collect::<Vec<_>>(),
        "bots": bots.collect::<Vec<_>>(),
        "notes": digest(&seen.bots, notes, now),
    })
}

/// Fasst Warnungen und Fehler zusammen: Bot, Bereich, Art und Zahl statt des Textes.
fn digest(bots: &[BotView], notes: &[Value], now: u64) -> Vec<Value> {
    let numbers = bots.iter().zip(1usize..);
    let numbers: HashMap<_, _> = numbers.map(|(bot, n)| (bot.id.as_str(), n)).collect();
    let mut all = BTreeMap::new();
    for note in notes {
        // Ohne Bot kommt die Meldung vom Programm. Gibt es den Bot nicht mehr, faellt sie weg.
        let bot = match note["bot"].as_str() {
            Some(id) => match numbers.get(id) {
                Some(number) => Some(*number),
                None => continue,
            },
            None => None,
        };
        let area = note["area"].as_str().unwrap_or_default();
        let area = MODULES.iter().find(|m| **m == area).copied();
        let level = match note["level"].as_str() {
            Some("error") => "error",
            _ => "warn",
        };
        let text = note["text"].as_str().unwrap_or_default();
        let key = (bot, area, level, kind(text), code(text));
        let (times, last) = all.entry(key).or_insert((0, 0));
        *times += note["times"].as_u64().unwrap_or(1);
        *last = note["at"].as_u64().unwrap_or(0).max(*last);
    }
    let mut all: Vec<_> = all.into_iter().collect();
    all.sort_by_key(|(_, (_, last))| std::cmp::Reverse(*last));
    let rows = all.into_iter().take(MAX_NOTES);
    let rows = rows.map(|((bot, area, level, kind, code), (times, last))| {
        json!({
            "bot": bot,
            "module": area,
            "level": level,
            "kind": kind,
            "discord_code": code,
            "times": times,
            "last_hours": now.saturating_sub(last / 1000) / 3600,
        })
    });
    rows.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        journal::Tally,
        manager::{Pulse, ServerView},
    };

    fn bot(id: &str) -> BotView {
        BotView {
            id: id.into(),
            name: format!("Name-{id}"),
            modules: vec!["ping".into()],
            rules: String::new(),
            has_token: true,
            has_ai_key: false,
            servers: vec![],
            status: Status::Online,
            error: None,
            username: None,
            guilds: Some(2),
            application_id: Some(format!("app-{id}")),
            avatar: None,
            presence: Default::default(),
            pulse: None,
        }
    }

    fn seen(bots: Vec<BotView>) -> Seen {
        Seen {
            measured: Measured::default(),
            tools: Tools::default(),
            bots,
            backup: None,
            second: None,
            load: None,
            processes: None,
        }
    }

    fn codes(bots: &[BotView]) -> Vec<&'static str> {
        flaws(bots).into_iter().map(|flaw| flaw.code).collect()
    }

    #[test]
    fn wrong_settings_stand_out() {
        assert_eq!(codes(&[bot("a"), bot("b")]), [""; 0]);
        let with = |change: fn(&mut BotView)| {
            let mut bot = bot("a");
            change(&mut bot);
            codes(&[bot])
        };
        assert_eq!(with(|b| b.has_token = false), ["no-token"]);
        assert_eq!(with(|b| b.modules.clear()), ["no-modules"]);
        assert_eq!(with(|b| b.modules.push("ai".into())), ["no-ai-key"]);
        assert_eq!(with(|b| b.guilds = Some(0)), ["no-servers"]);
        assert_eq!(with(|b| b.status = Status::Error), ["halted"]);
        assert_eq!(with(|b| b.status = Status::Stopped), [""; 0]);
        let twins = [
            bot("a"),
            BotView {
                id: "b".into(),
                ..bot("a")
            },
        ];
        assert_eq!(codes(&twins), ["same-application"; 2]);

        // Was den Bot anhaelt, steht vor den Hinweisen zu anderen.
        let mut failed = bot("b");
        failed.status = Status::Error;
        failed.error = Some("Discord lehnt das Token ab.".into());
        let mut empty = bot("a");
        empty.modules.clear();
        let found = flaws(&[empty, failed]);
        assert_eq!((found[0].code, found[0].help), ("token", Some("token")));
        assert_eq!((found[0].state, found[1].state), (Grade::Bad, Grade::Note));
    }

    #[test]
    fn messages_become_fixed_words() {
        for (text, expected) in [
            ("Discord lehnt die angeforderten Intents ab.", "intents"),
            ("yt-dlp: Sign in to confirm", "source"),
            ("Discord antwortet nicht.", "connection"),
            ("Discord lehnt das ab (Code 50013)", "rights"),
            ("Etwas ganz anderes", "other"),
        ] {
            assert_eq!(kind(text), expected, "{text}");
        }
        assert_eq!(code("Discord lehnt das ab (Code 50013): x"), Some(50013));
        for odd in [
            "",
            "Code ",
            "Code 12",
            "Code 1200000000000000002",
            "Code ä",
            "(Code 123456)",
            "(Code 500131)",
        ] {
            assert_eq!(code(odd), None, "{odd}");
        }
        assert_eq!(short("7.1-full_build-www.gyan.dev"), "7.1");
        assert_eq!(short("2026.12.08"), "2026.12.08");
        assert_eq!(short("N-118193-g5f38c82536"), "unbekannt");
        assert_eq!(short(""), "unbekannt");
        assert_eq!(day(1_798_502_400), "2026-12-29");
    }

    /// Jedes freie Feld traegt ein Zeichen, das im Bericht nicht vorkommen darf.
    #[test]
    fn the_report_names_nobody() {
        let secret = "GEHEIM";
        let mut own = bot("GEHEIM-1");
        own.name = "GEHEIM-Name".into();
        own.rules = "GEHEIM-Regel".into();
        own.modules.push("GEHEIM-Modul".into());
        own.username = Some("GEHEIM#1".into());
        own.application_id = Some("GEHEIM-App".into());
        own.avatar = Some("https://cdn.discordapp.com/GEHEIM".into());
        own.error = Some("Token von GEHEIM (Code 50013)".into());
        own.servers = vec![ServerView {
            id: "GEHEIM-2".into(),
            name: "GEHEIM-Server".into(),
            available: false,
        }];
        own.pulse = Some(Pulse {
            since: Some(1),
            latency: Some(900),
            tally: Tally {
                commands: 7,
                trouble: 3,
            },
        });
        let mut seen = seen(vec![bot("b"), own]);
        seen.tools.ffmpeg = Some("7.1-GEHEIM".into());
        seen.tools.ytdlp = Some("2026.12.08".into());
        seen.second = Some(offsite::View {
            on: true,
            url: "https://GEHEIM.example".into(),
            user: "GEHEIM".into(),
            error: Some("GEHEIM".into()),
            ..Default::default()
        });
        let checks = [Finding {
            state: Grade::Bad,
            title: "Zweiter Faktor".into(),
            text: "Ohne Passkey: GEHEIM".into(),
            help: None,
        }];
        let now = 1_798_502_400;
        let note = |bot: Value, area: &str| {
            json!({
                "id": 1, "at": (now - 7200) * 1000, "level": "error", "area": area, "bot": bot,
                "text": "GEHEIM fehlt ein Recht (Code 50013)", "server": "GEHEIM", "times": 4,
            })
        };
        let notes = [
            note(json!("GEHEIM-1"), "music"),
            note(json!("GEHEIM-1"), "music"),
            note(Value::Null, "GEHEIM"),
            note(json!("GEHEIM-weg"), "music"),
        ];
        let report = anonymous(&seen, &checks, &notes, Some("9.0.0"), now);
        let text = report.to_string();
        assert!(!text.contains(secret), "{text}");
        for part in ["discordapp", "example", "https"] {
            assert!(!text.contains(part), "{part}: {text}");
        }

        // Was zum Helfen noetig ist, steht trotzdem darin.
        assert_eq!(report["day"], "2026-12-29");
        assert_eq!(report["tools"]["ffmpeg"], "7.1");
        assert_eq!(report["checks"][0]["state"], "bad");
        assert_eq!(report["backup"]["second"]["failed"], true);
        let second = &report["bots"][1];
        assert_eq!(
            (&second["bot"], &second["commands"]),
            (&json!(2), &json!(7))
        );
        assert_eq!(second["modules"], json!(["ping"]));
        assert_eq!(second["problems"], json!(["token", "servers-away", "slow"]));
        let notes = report["notes"].as_array().unwrap();
        assert_eq!(notes.len(), 2);
        let bot = notes.iter().find(|note| note["bot"] == 2).unwrap();
        let expected = json!({"bot": 2, "module": "music", "level": "error", "kind": "rights",
            "discord_code": 50013, "times": 8, "last_hours": 2});
        assert_eq!(*bot, expected);
    }

    #[test]
    fn a_huge_folder_is_not_counted() {
        let folder = std::env::temp_dir().join(format!("discord-bmi-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(folder.join("a")).unwrap();
        std::fs::write(folder.join("x"), [0; 10]).unwrap();
        std::fs::write(folder.join("a/y"), [0; 5]).unwrap();
        assert_eq!(weight(folder.clone(), 3), Some(15));
        assert_eq!(weight(folder.clone(), 2), None);
        std::fs::remove_dir_all(&folder).unwrap();
        // Ohne Musik gibt es den Ordner noch nicht.
        assert_eq!(weight(folder, 3), Some(0));
    }
}
