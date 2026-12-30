//! Viele Leute und Bots zugleich: Rechte unter Last, eine kurze Lastprobe und ein Dauertest,
//! der den Speicher beobachtet. Alles simuliert, Einstellungen stehen in `tests/README.md`.

mod common;
mod fake;

use std::{
    collections::BTreeMap,
    future::Future,
    io::Write,
    path::Path,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

use axum::{
    http::{Method, StatusCode},
    Router,
};
use bot_manager::{
    discord::DiscordConnector,
    journal::{self, Here},
    manager::{Connector, Exit, Manager, Session, Status},
    secret::Secret,
    state,
    system::Meter,
};
use common::{ask, invite, online, only, set_up, sign_in, token, until, Fake, Folder, Machine};
use futures::{future::BoxFuture, FutureExt};
use rand::Rng;
use serde_json::{json, Value};
use tokio::task::JoinSet;

/// Eine Zahl aus der Umgebung. Ein Tippfehler soll auffallen statt still zu verschwinden.
fn setting(name: &str, usual: u64) -> u64 {
    match std::env::var(name) {
        Ok(text) if !text.is_empty() => text
            .parse()
            .unwrap_or_else(|_| panic!("{name} muss eine ganze Zahl sein, nicht {text:?}")),
        _ => usual,
    }
}

fn between(least: u64, most: u64) -> u64 {
    rand::rng().random_range(least..=most)
}

/// Mit eigener Laufzeit: So ist wirklich alles beendet, bevor der Ordner verschwindet.
fn run<T>(task: impl Future<Output = T>) -> T {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .unwrap();
    let done = runtime.block_on(task);
    runtime.shutdown_timeout(Duration::from_secs(20));
    done
}

fn create(manager: &Manager, name: &str, n: usize, modules: &[&str]) -> String {
    let new = json!({"name": name, "token": token(n), "modules": modules, "rules": ""});
    let made = manager.create(serde_json::from_value(new).unwrap());
    made.unwrap().id
}

/// Was die Leute aendern: Name und Regeln jedes Bots.
fn configs(manager: &Manager) -> Vec<[String; 3]> {
    let all = manager.list().into_iter();
    all.map(|bot| [bot.id, bot.name, bot.rules]).collect()
}

// ---------------------------------------------------------------- Rechte

const ROLES: [&str; 4] = ["none", "view", "edit", "owner"];

/// Jede Anfrage und was sie ohne Freigabe, mit Lesen, mit Aendern und als Besitzer ergibt.
const ALLOWED: [(&str, &str, [u16; 4]); 6] = [
    ("GET", "/log", [404, 403, 200, 200]),
    ("PUT", "", [404, 403, 200, 200]),
    ("GET", "/rights", [404, 403, 403, 200]),
    ("GET", "/metrics/1h", [404, 200, 200, 200]),
    ("POST", "/stop", [404, 403, 200, 200]),
    ("POST", "/start", [404, 403, 200, 200]),
];

async fn share(app: &Router, chief: &str, bot: &str, name: &str, level: Value) {
    let path = format!("/api/bots/{bot}/rights");
    let body = Some(json!({"name": name, "level": level}));
    let (status, answer) = ask(app, chief, Method::PUT, &path, body).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
}

fn config(text: &str) -> Option<Value> {
    Some(json!({"name": text, "modules": ["ping"], "rules": text}))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn people_with_different_rights_work_at_the_same_time() {
    const ROUNDS: usize = 4;
    let folder = Folder::new();
    let file = folder.db();
    let machine = Machine::open(&file, Arc::new(Fake::default())).await;
    let app = &machine.app;
    let chief = set_up(app, "Chef").await;
    let bots: Vec<_> = (0..3)
        .map(|n| create(&machine.manager, &format!("Bot {n}"), n, &["ping"]))
        .collect();
    let bots = Arc::new(bots);

    // Von jeder Stufe zwei Leute, dazu Wanda, deren Rechte sich staendig aendern.
    let mut names: Vec<_> = (0..8).map(|n| format!("Person {n}")).collect();
    names.push("Wanda".into());
    let mut cookies = invite(app, &chief, &[], &names).await;
    let wanda = cookies.pop().unwrap();
    for (n, name) in names[..8].iter().enumerate() {
        for bot in bots.iter().filter(|_| n % 4 > 0) {
            share(app, &chief, bot, name, json!(ROLES[n % 4])).await;
        }
    }

    // Wie viele Aenderungen je Bot angenommen wurden.
    let changes: Arc<Vec<AtomicU64>> = Arc::new(bots.iter().map(|_| AtomicU64::new(0)).collect());
    let mut work = JoinSet::new();
    for (n, cookie) in cookies.iter().cloned().enumerate() {
        let (app, bots, changes) = (app.clone(), bots.clone(), changes.clone());
        work.spawn(async move {
            let role = n % 4;
            for round in 0..ROUNDS {
                let (_, seen) = ask(&app, &cookie, Method::GET, "/api/bots", None).await;
                let seen = seen.as_array().unwrap();
                assert_eq!(seen.len(), if role > 0 { 3 } else { 0 });
                assert!(seen.iter().all(|bot| bot["level"] == ROLES[role]));
                for (at, bot) in bots.iter().enumerate() {
                    for (method, end, expected) in ALLOWED {
                        let own = format!("Person {n} Runde {round}");
                        let change = method == "PUT";
                        let body = if change { config(&own) } else { None };
                        let path = format!("/api/bots/{bot}{end}");
                        let method = method.parse().unwrap();
                        let (status, answer) = ask(&app, &cookie, method, &path, body).await;
                        assert_eq!(
                            status.as_u16(),
                            expected[role],
                            "{} {path}: {answer}",
                            ROLES[role]
                        );
                        if change && status == StatusCode::OK {
                            // Die Antwort zeigt die eigene Aenderung, nicht die eines anderen.
                            assert_eq!(answer["name"], own);
                            changes[at].fetch_add(1, Ordering::Relaxed);
                        }
                    }
                }
            }
        });
    }

    // Eine Freigabe gilt ab der naechsten Anfrage, und genauso, wenn sie wieder weg ist.
    let (own, all, count, admin) = (app.clone(), bots.clone(), changes.clone(), chief.clone());
    work.spawn(async move {
        for round in 0..ROUNDS {
            for (level, expected) in [("edit", 200), ("view", 403), ("none", 404)] {
                let new = if level == "none" {
                    Value::Null
                } else {
                    json!(level)
                };
                share(&own, &admin, &all[0], "Wanda", new).await;
                let path = format!("/api/bots/{}", all[0]);
                let body = config(&format!("Wanda Runde {round}"));
                let (status, _) = ask(&own, &wanda, Method::PUT, &path, body).await;
                assert_eq!(status.as_u16(), expected, "Wanda mit {level}");
                if status == StatusCode::OK {
                    count[0].fetch_add(1, Ordering::Relaxed);
                }
            }
        }
    });
    while let Some(done) = work.join_next().await {
        done.unwrap();
    }

    // Keine Aenderung ging verloren, und Name und Regeln stammen immer von derselben Person.
    let mut last = vec![];
    for (at, bot) in bots.iter().enumerate() {
        let path = format!("/api/bots/{bot}/configs");
        let (_, history) = ask(app, &chief, Method::GET, &path, None).await;
        let all = history["revisions"].as_array().unwrap();
        let accepted = changes[at].load(Ordering::Relaxed);
        assert_eq!(all[0]["number"], json!(accepted + 1));
        assert!(all.len() <= 30);
        for own in all.iter().filter(|own| own["number"] != 1) {
            assert_eq!(own["name"], own["rules"]);
        }
        last.push(all[0]["name"].clone());
    }

    // Nach einem Neustart ist alles noch so, auch die Rechte.
    machine.close().await;
    let machine = Machine::open(&file, Arc::new(Fake::default())).await;
    let app = &machine.app;
    let (_, seen) = ask(app, &chief, Method::GET, "/api/bots", None).await;
    let seen = seen.as_array().unwrap();
    let names: Vec<_> = seen.iter().map(|bot| bot["name"].clone()).collect();
    assert_eq!(names, last);
    for (n, cookie) in cookies.iter().enumerate() {
        let path = format!("/api/bots/{}/log", bots[0]);
        let (status, _) = ask(app, cookie, Method::GET, &path, None).await;
        assert_eq!(status.as_u16(), ALLOWED[0].2[n % 4]);
    }
    machine.close().await;
}

// ---------------------------------------------------------------- Benutzer

/// Ein angemeldeter Mensch. Wer aendern darf, kam ueber die Gruppe `Helfer` herein.
#[derive(Clone)]
struct Person {
    name: String,
    cookie: String,
    editor: bool,
}

/// Richtet das Dashboard ein und laedt die Leute ueber zwei Gruppen ein.
async fn people(app: &Router, count: usize) -> Vec<Person> {
    let chief = set_up(app, "Chef").await;
    for (name, level) in [("Leser", "view"), ("Helfer", "edit")] {
        let new = json!({"name": name, "note": "", "bots": 0, "users": false, "history": false,
            "rights": {"*": level}});
        let (status, answer) = ask(app, &chief, Method::POST, "/api/groups", Some(new)).await;
        assert_eq!(status, StatusCode::CREATED, "{answer}");
    }
    let (_, groups) = ask(app, &chief, Method::GET, "/api/groups", None).await;
    let mut all = vec![];
    for (group, editor) in [("Leser", false), ("Helfer", true)] {
        let found = groups.as_array().unwrap().iter();
        let found = found.filter(|own| own["name"] == group);
        let ids: Vec<_> = found
            .map(|own| own["id"].as_str().unwrap().to_owned())
            .collect();
        let names = (0..count).filter(|n| (n % 2 == 1) == editor);
        let names: Vec<_> = names.map(|n| format!("Person {n}")).collect();
        // Ein Link gilt fuer hoechstens 100 Leute.
        for names in names.chunks(100) {
            let cookies = invite(app, &chief, &ids, names).await;
            let new = names.iter().zip(cookies).map(|(name, cookie)| Person {
                name: name.clone(),
                cookie,
                editor,
            });
            all.extend(new);
        }
    }
    all
}

/// Was jemand im Dashboard tut, der Reihe nach. Nichts davon fragt Discord oder verlangt,
/// dass man sich noch einmal ausweist.
const STEPS: [(&str, &str, bool); 9] = [
    ("GET", "/api/me", false),
    ("GET", "/api/bots", false),
    ("GET", "BOT/metrics/1h", false),
    ("GET", "/api/activity", false),
    ("GET", "BOT/uptime", false),
    ("GET", "BOT/log", true),
    ("PUT", "BOT", true),
    ("POST", "BOT/stop", true),
    ("POST", "BOT/start", true),
];

/// Ein Schritt an diesem Bot. `Err`: eine andere Antwort als erwartet.
async fn step(
    app: &Router,
    who: &Person,
    bot: &(String, Value),
    step: usize,
    round: u64,
) -> Result<Duration, String> {
    let (method, path, edits) = STEPS[step % STEPS.len()];
    let (id, modules) = bot;
    let text = format!("{} {round}", who.name);
    let body = json!({"name": text, "modules": modules, "rules": text});
    let body = (method == "PUT").then_some(body);
    let path = path.replace("BOT", &format!("/api/bots/{id}"));
    let expected = match edits && !who.editor {
        true => StatusCode::FORBIDDEN,
        false => StatusCode::OK,
    };
    let began = Instant::now();
    let (status, answer) = ask(app, &who.cookie, method.parse().unwrap(), &path, body).await;
    let took = began.elapsed();
    match status == expected {
        true => Ok(took),
        false => Err(format!(
            "{method} {path} von {}: {status} {answer}",
            who.name
        )),
    }
}

// ---------------------------------------------------------------- Last

#[test]
fn many_people_and_bots_get_answers_in_time() {
    let folder = Folder::new();
    run(load(&folder.db()));
}

async fn load(file: &Path) {
    let bots = setting("BMI_TEST_BOTS", 50) as usize;
    let users = setting("BMI_TEST_USERS", 12) as usize;
    let rounds = setting("BMI_TEST_ROUNDS", 5);
    let slowest = Duration::from_millis(setting("BMI_TEST_SLOWEST_MS", 10_000));
    assert!(bots > 0 && users > 0 && rounds > 0);

    let machine = Machine::open(file, Arc::new(Fake::default())).await;
    let all: Vec<_> = (0..bots)
        .map(|n| create(&machine.manager, &format!("Bot {n}"), n, &["ping"]))
        .collect();
    for id in &all {
        machine.manager.start(id).await.unwrap();
    }
    let all: Arc<Vec<_>> = Arc::new(all.into_iter().map(|id| (id, json!(["ping"]))).collect());
    assert!(machine.manager.save().await);
    until("alle Bots", || online(&machine.manager) == bots).await;

    let began = Instant::now();
    let mut work = JoinSet::new();
    for (n, who) in people(&machine.app, users).await.into_iter().enumerate() {
        let (app, all) = (machine.app.clone(), all.clone());
        work.spawn(async move {
            let mut times = vec![];
            for round in 0..rounds {
                let bot = &all[(n * 7 + round as usize) % all.len()];
                for (at, what) in STEPS.into_iter().enumerate() {
                    let took = step(&app, &who, bot, at, round).await;
                    times.push((took.unwrap_or_else(|e| panic!("{e}")), what));
                }
            }
            times
        });
    }
    println!("Einrichten: {:.1} s", began.elapsed().as_secs_f32());
    let began = Instant::now();
    let mut times = vec![];
    while let Some(done) = work.join_next().await {
        times.extend(done.unwrap());
    }
    let passed = began.elapsed().as_secs_f32();
    times.sort();
    let at = |percent: usize| times[(times.len() - 1) * percent / 100].0;
    let (longest, (method, path, _)) = times[times.len() - 1];
    println!(
        "{bots} Bots, {users} Benutzer, {} Anfragen in {passed:.1} s, {:.0} je Sekunde. \
         Hälfte unter {:?}, 95 % unter {:?}, längste {longest:?} ({method} {path})",
        times.len(),
        times.len() as f32 / passed.max(0.001),
        at(50),
        at(95),
    );
    assert!(
        longest <= slowest,
        "{method} {path} brauchte {longest:?}, erlaubt sind {slowest:?}"
    );

    // Alles, was angenommen wurde, steht auch auf der Platte.
    let before = configs(&machine.manager);
    machine.close().await;
    let machine = Machine::open(file, Arc::new(Fake::default())).await;
    assert_eq!(configs(&machine.manager), before);
    until("alle Bots", || online(&machine.manager) == bots).await;
    machine.close().await;
}

// ---------------------------------------------------------------- Dauertest

/// Bots mit dem Modul `levels` sprechen ueber das echte Protokoll mit dem nachgemachten
/// Discord, die anderen sind ganz simuliert.
struct Mixed {
    real: DiscordConnector,
    /// Nach so vielen Sekunden bricht eine simulierte Verbindung ab.
    lasts: (u64, u64),
}

impl Connector for Mixed {
    fn run(&self, session: Session) -> BoxFuture<'static, Exit> {
        match session.bot.has("levels") {
            true => self.real.run(session),
            false => simulate(session, between(self.lasts.0, self.lasts.1)).boxed(),
        }
    }

    // Ohne das ginge jede Frage an das echte Discord.
    fn http(&self, token: &Secret) -> serenity::all::Http {
        self.real.http(token)
    }
}

/// Fuehrt Befehle aus, bis die Verbindung abbricht oder jemand den Bot stoppt.
async fn simulate(session: Session, lasts: u64) -> Exit {
    session.update(|live| {
        live.status = Status::Online;
        live.error = None;
        live.guilds = Some(3);
    });
    let end = Instant::now() + Duration::from_secs(lasts);
    while Instant::now() < end {
        let pause = Duration::from_millis(between(200, 1500));
        tokio::select! {
            _ = session.cancelled() => return Exit::Retry("Gestoppt".into()),
            _ = tokio::time::sleep(pause) => {}
        }
        let took = Duration::from_millis(between(5, 400));
        let failed = between(1, 50) == 1;
        session.bot.usage.command(Some("/ping"), took, failed);
        let note = async { journal::command("ping", "/ping", took) };
        journal::within(Some(Here::new(&session.bot)), note).await;
        session.update(|live| live.latency = Some(between(20, 90)));
    }
    Exit::Retry("Die simulierte Verbindung ist weg".into())
}

/// Eine Nachricht, wie Discord sie den Bots meldet.
fn message(n: u64) -> Value {
    let guild = fake::guild_id(n % 2);
    let user = 1000 + n % 200;
    json!({
        "id": (1_000_000 + n).to_string(), "channel_id": (guild + 1).to_string(),
        "guild_id": guild.to_string(), "type": 0, "content": "Hallo zusammen",
        "author": {"id": user.to_string(), "username": format!("mitglied{user}"),
            "discriminator": "0", "avatar": null, "bot": false},
        "member": {"roles": [], "deaf": false, "mute": false, "nick": null,
            "joined_at": "2026-01-01T00:00:00Z"},
        "timestamp": "2026-01-01T00:00:00Z", "edited_timestamp": null, "tts": false,
        "mention_everyone": false, "mentions": [], "mention_roles": [], "attachments": [],
        "embeds": [], "pinned": false
    })
}

/// Was waehrend des Dauertests zusammenkam.
#[derive(Default)]
struct Tally {
    asked: AtomicU64,
    /// Millisekunden der laengsten Antwort.
    longest: AtomicU64,
    wrong: AtomicU64,
    /// Nur die ersten, sonst wuechse der Speicher am Test selbst.
    examples: Mutex<Vec<String>>,
}

impl Tally {
    fn add(&self, done: Result<Duration, String>) {
        self.asked.fetch_add(1, Ordering::Relaxed);
        match done {
            Ok(took) => {
                let took = took.as_millis() as u64;
                self.longest.fetch_max(took, Ordering::Relaxed);
            }
            Err(text) => {
                self.wrong.fetch_add(1, Ordering::Relaxed);
                let mut examples = self.examples.lock().unwrap();
                if examples.len() < 5 {
                    examples.push(text);
                }
            }
        }
    }
}

/// Bedient das Dashboard mit Pausen, wie ein Mensch sie macht, und meldet sich ab und zu neu
/// an.
async fn use_dashboard(
    app: Router,
    mut who: Person,
    bots: Arc<Vec<(String, Value)>>,
    tally: Arc<Tally>,
    door: Arc<tokio::sync::Mutex<()>>,
) {
    for n in 1..=u64::MAX {
        tokio::time::sleep(Duration::from_millis(between(100, 900))).await;
        let bot = &bots[between(0, bots.len() as u64 - 1) as usize];
        let at = between(0, STEPS.len() as u64 - 1) as usize;
        tally.add(step(&app, &who, bot, at, n).await);
        // Hier gibt es nur eine Adresse, und die darf nicht beliebig oft zugleich anklopfen.
        if n % 200 == 0 {
            let _one = door.lock().await;
            ask(&app, &who.cookie, Method::POST, "/api/logout", None).await;
            who.cookie = sign_in(&app, &who.name).await;
        }
    }
}

struct Sample {
    second: u64,
    /// Bytes, die das Testprogramm belegt. `None`: Dieses System verraet es nicht.
    memory: Option<u64>,
    database: u64,
    log: u64,
    online: usize,
    asked: u64,
}

fn size(file: &Path, end: &str) -> u64 {
    let mut name = file.as_os_str().to_owned();
    name.push(end);
    std::fs::metadata(name).map_or(0, |found| found.len())
}

const MB: u64 = 1 << 20;

fn median(mut all: Vec<u64>) -> u64 {
    all.sort_unstable();
    all[all.len() / 2]
}

/// Um wie viele MB der Speicher von nach dem Warmlaufen bis zum Ende gewachsen ist. Mittlere
/// Werte ueber laengere Abschnitte, weil einzelne Messungen springen.
fn growth(samples: &[Sample]) -> Option<i64> {
    let all: Vec<_> = samples.iter().filter_map(|own| own.memory).collect();
    if all.len() < 8 {
        return None;
    }
    let part = |from: usize, to: usize| {
        let cut = &all[all.len() * from / 100..all.len() * to / 100];
        median(cut.to_vec()) as i64
    };
    Some((part(75, 100) - part(25, 50)) / MB as i64)
}

#[test]
fn growth_ignores_the_start_and_single_peaks() {
    let of = |memory: &dyn Fn(u64) -> u64| {
        let all: Vec<_> = (0..40)
            .map(|second| Sample {
                second,
                memory: Some(memory(second) * MB),
                database: 0,
                log: 0,
                online: 0,
                asked: 0,
            })
            .collect();
        growth(&all)
    };
    assert_eq!(of(&|n| if n < 8 { n * 10 } else { 100 }), Some(0));
    assert_eq!(of(&|n| if n == 38 { 900 } else { 100 }), Some(0));
    assert_eq!(of(&|n| 100 + n), Some(20));
    assert_eq!(growth(&[]), None);
}

/// Laeuft bei jedem Testlauf mit, damit der lange Lauf nicht unbemerkt kaputtgeht. Ueber den
/// Speicher sagt er nichts: Dafuer ist er zu kurz, und die anderen Tests laufen daneben.
#[test]
fn the_endurance_run_works_for_a_few_seconds() {
    let folder = Folder::new();
    run(endure(&folder.db(), 6, 6, 3, 1, None));
}

/// Der eigentliche Dauertest, nur auf Wunsch. Aufruf und Einstellungen: `tests/README.md`.
#[test]
#[ignore = "dauert so lange, wie BMI_TEST_SECONDS sagt"]
fn endurance() {
    let folder = Folder::new();
    let seconds = setting("BMI_TEST_SECONDS", 600);
    let bots = setting("BMI_TEST_BOTS", 50) as usize;
    let users = setting("BMI_TEST_USERS", 12) as usize;
    let real = setting("BMI_TEST_REAL", 3) as usize;
    let most = setting("BMI_TEST_MEMORY_MB", 64);
    assert!(seconds >= 60, "Unter einer Minute sagt der Speicher nichts");
    run(endure(&folder.db(), seconds, bots, users, real, Some(most)));
}

/// `real`: So viele der Bots nutzen das echte Protokoll. `most`: So viele MB darf der Speicher
/// nach dem Warmlaufen noch wachsen.
async fn endure(
    file: &Path,
    seconds: u64,
    bots: usize,
    users: usize,
    real: usize,
    most: Option<u64>,
) {
    assert!(bots > 0 && users > 0 && real <= bots);
    let discord = fake::start(1, 2, 5).await;
    // Wer ein Level aufsteigt, bekommt eine Nachricht.
    for guild in [0, 1].map(fake::guild_id) {
        let path = format!("POST /channels/{}/messages", guild + 1);
        let answer = (200, message(0));
        discord.answers.lock().unwrap().insert(path, answer);
    }
    let connector = Mixed {
        real: DiscordConnector {
            api: Some(discord.url.clone()),
        },
        // Ab einer Minute gilt eine Verbindung als stabil, und der naechste Versuch kommt sofort.
        lasts: if seconds < 60 { (1, 3) } else { (65, 240) },
    };
    let machine = Machine::open(file, Arc::new(connector)).await;
    let manager = machine.manager.clone();
    let all: Vec<_> = (0..bots)
        .map(|n| {
            let modules: &[&str] = if n < real {
                &["ping", "levels"]
            } else {
                &["ping"]
            };
            let id = create(&manager, &format!("Bot {n}"), n, modules);
            (id, json!(modules))
        })
        .collect();
    let all = Arc::new(all);
    for (id, _) in all.iter() {
        manager.start(id).await.unwrap();
    }
    until("die echten Verbindungen", || {
        let own = manager.list().into_iter().take(real);
        own.filter(|bot| bot.status == Status::Online).count() == real
    })
    .await;
    // Sonst entstuende die Sicherung vielleicht, bevor die Bots darin stehen.
    assert!(manager.save().await);
    // Wie in `main`: laufend speichern, sichern, messen und die Verfuegbarkeit pruefen.
    let mut background = JoinSet::new();
    background.spawn(manager.clone().autosave());
    background.spawn(machine.monitor.clone().run());

    let tally = Arc::new(Tally::default());
    let door = Arc::new(tokio::sync::Mutex::new(()));
    let mut work = JoinSet::new();
    for who in people(&machine.app, users).await {
        let (app, all, tally) = (machine.app.clone(), all.clone(), tally.clone());
        work.spawn(use_dashboard(app, who, all, tally, door.clone()));
    }
    let events = discord.events.clone();
    work.spawn(async move {
        for n in 0..=u64::MAX {
            // Ohne verbundene Bots hoert niemand zu.
            let _ = events.send(("MESSAGE_CREATE", message(n)));
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    });

    let samples = watch(file, seconds, &manager, &tally, &discord).await;
    // Bricht jemand vorher ab, steckt darin die Meldung des gescheiterten Tests.
    while let Some(done) = work.try_join_next() {
        done.unwrap();
    }
    work.shutdown().await;
    background.shutdown().await;

    let (asked, wrong) = (&tally.asked, &tally.wrong);
    let (asked, wrong) = (asked.load(Ordering::Relaxed), wrong.load(Ordering::Relaxed));
    let grown = growth(&samples);
    println!(
        "{seconds} s mit {bots} Bots und {users} Benutzern: {asked} Anfragen, {wrong} falsch \
         beantwortet, längste {} ms, Speicher nach dem Warmlaufen {}",
        tally.longest.load(Ordering::Relaxed),
        grown.map_or("nicht messbar".into(), |mb| format!("{mb:+} MB")),
    );
    assert!(asked > 0);
    assert_eq!(wrong, 0, "{:#?}", tally.examples.lock().unwrap());
    if let (Some(most), Some(grown)) = (most, grown) {
        assert!(
            grown <= most as i64,
            "Der Speicher wuchs um {grown} MB, erlaubt sind {most} MB"
        );
    }
    let log = samples.iter().map(|own| own.log).max().unwrap_or(0);
    assert!(log < 64 * MB, "Die Datei -wal wurde {} MB groß", log / MB);

    // Beenden klappt auch nach langer Zeit zuegig, und der Stand ist vollstaendig.
    let before = configs(&manager);
    drop(manager);
    let closing = tokio::time::timeout(Duration::from_secs(60), machine.close()).await;
    closing.expect("Das Beenden dauert länger als eine Minute");
    state::is_intact(file).unwrap();
    let machine = Machine::open(file, Arc::new(Fake::default())).await;
    assert_eq!(configs(&machine.manager), before);
    machine.close().await;

    // Die Nachrichten kamen ueber das echte Protokoll bis in die Datenbank.
    if real > 0 {
        let columns = ["module", "field"].map(str::to_owned);
        let rows = only(file, "data", &columns);
        let users = r#"[Text("levels"), Text("users")]"#;
        assert!(rows.iter().any(|row| row == users), "{rows:?}");
    }
    if seconds >= 60 {
        check_backup(file).await;
    }
}

/// Nimmt regelmaessig Proben und schreibt sie sofort weg. So laesst sich ein langer Lauf
/// mitlesen, und nach einem Abbruch ist das Bisherige noch da.
async fn watch(
    file: &Path,
    seconds: u64,
    manager: &Manager,
    tally: &Tally,
    discord: &fake::Discord,
) -> Vec<Sample> {
    let path = std::env::var_os("BMI_TEST_CSV").filter(|path| !path.is_empty());
    // Der kurze Lauf soll die Werte des langen nicht ueberschreiben.
    let mut table = path.filter(|_| seconds >= 60).map(|path| {
        let mut file = std::fs::File::create(path).unwrap();
        let head = "sekunde;speicher_mb;datenbank_kb;wal_kb;online;anfragen";
        writeln!(file, "{head}").unwrap();
        file
    });
    let every = Duration::from_millis((seconds * 1000 / 200).clamp(250, 30_000));
    let mut meter = Meter::new();
    let mut samples = vec![];
    let began = Instant::now();
    while began.elapsed() < Duration::from_secs(seconds) {
        tokio::time::sleep(every).await;
        // Das nachgemachte Discord merkt sich sonst jede Anfrage.
        discord.calls.lock().unwrap().clear();
        discord.identified.lock().unwrap().clear();
        let own = Sample {
            second: began.elapsed().as_secs(),
            memory: meter.read().program.memory,
            database: size(file, ""),
            log: size(file, "-wal"),
            online: online(manager),
            asked: tally.asked.load(Ordering::Relaxed),
        };
        let line = format!(
            "{};{};{};{};{};{}",
            own.second,
            own.memory
                .map_or(String::new(), |memory| (memory / MB).to_string()),
            own.database / 1024,
            own.log / 1024,
            own.online,
            own.asked
        );
        println!("{line}");
        if let Some(table) = &mut table {
            writeln!(table, "{line}").unwrap();
        }
        samples.push(own);
    }
    samples
}

/// Die Sicherung, die nebenbei entstand, taugt allein als Neuanfang.
async fn check_backup(file: &Path) {
    let folder = file.with_file_name("backups");
    let mut all = BTreeMap::new();
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        all.insert(path.file_name().unwrap().to_owned(), path);
    }
    let (_, newest) = all.pop_last().expect("keine Sicherung");
    state::is_intact(&newest).unwrap();
    let new = Folder::new();
    std::fs::copy(newest, new.db()).unwrap();
    let machine = Machine::open(&new.db(), Arc::new(Fake::default())).await;
    assert!(!machine.manager.list().is_empty());
    machine.close().await;
}
