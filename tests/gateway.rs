//! Verbindung zu einem nachgemachten Discord, mit echtem Gateway-Protokoll.

mod fake;

use std::{
    sync::{atomic::Ordering, Arc},
    time::Duration,
};

use axum::{body::Body, http::Request};
use bot_manager::{
    auth::Auth,
    discord::DiscordConnector,
    fleet::{Bots, Fleet},
    manager::{BotView, CreateBot, Manager, ManagerError, Status},
    uptime::{self, Monitor},
    web,
};
use serde_json::{json, Value};
use tower::ServiceExt;

/// `N` steht fuer die Nummer des Bots.
const TOKEN: &str = "TESTTESTTESTTESTTESTTEST.GEHEIM.00000000000000000000000000000N";

fn new_bot(n: usize) -> CreateBot {
    let token = TOKEN.replace('N', &n.to_string());
    serde_json::from_value(json!({
        "name": format!("Bot {n}"), "token": token, "modules": ["ping", "giveaway"], "rules": ""
    }))
    .unwrap()
}

async fn wait(manager: &Manager, what: &str, done: impl Fn(&BotView) -> bool) -> BotView {
    for _ in 0..600 {
        let bot = manager.list().remove(0);
        if done(&bot) {
            return bot;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let bot = manager.list().remove(0);
    panic!("{what}: {:?} {:?} {:?}", bot.status, bot.guilds, bot.error);
}

#[tokio::test(flavor = "multi_thread")]
async fn big_bots_use_as_many_connections_as_discord_wants() {
    let discord = fake::start(3, 10, 5).await;
    let api = Some(discord.url.clone());
    let manager = Manager::new(Arc::new(DiscordConnector { api }));
    let id = manager.create(new_bot(1)).unwrap().id;
    manager.start(&id).await.unwrap();

    let first = wait(&manager, "erste Verbindung", |b| b.guilds > Some(0)).await;
    assert_eq!(first.status, Status::Starting, "zwei Drittel fehlen noch");
    let bot = wait(&manager, "alle Verbindungen", |b| {
        b.status == Status::Online
    })
    .await;
    let all = |b: &BotView| {
        b.guilds == Some(10) && b.servers.len() == 10 && b.servers.iter().all(|s| s.available)
    };
    wait(&manager, "alle Server", all).await;
    assert_eq!(bot.error, None);
    assert_eq!(
        *discord.identified.lock().unwrap(),
        [(0, 3), (1, 3), (2, 3)]
    );
    let calls = discord.calls.lock().unwrap().clone();
    let commands = calls
        .iter()
        .filter(|c| c.starts_with("PUT /applications/77/commands"));
    assert_eq!(commands.count(), 1, "{calls:?}");

    // Faellt eine aus, ist der Bot nicht mehr ganz da. Danach stehen wieder alle.
    discord.closed.store(true, Ordering::Relaxed);
    discord.cut.send(1).unwrap();
    let part = |b: &BotView| {
        let text = b.error.as_deref().unwrap_or("");
        b.status == Status::Reconnecting && text.starts_with("2 von 3")
    };
    wait(&manager, "Ausfall", part).await;
    discord.closed.store(false, Ordering::Relaxed);
    let back = wait(&manager, "Rückkehr", |b| b.status == Status::Online).await;
    assert_eq!((back.guilds, back.error), (Some(10), None));
    manager.stop(&id).await.unwrap();
    assert_eq!(manager.list()[0].status, Status::Stopped);
}

/// Bricht das Netz weg, darf eine Verbindung weder haengen noch einen Prozessorkern
/// festhalten. Mit nur einem Arbeiter stuende sonst das ganze Programm.
#[tokio::test(flavor = "multi_thread", worker_threads = 1)]
async fn a_dead_network_blocks_nothing() {
    let responsive = |what: &'static str| async move {
        let free = tokio::time::timeout(Duration::from_secs(5), tokio::spawn(async {}));
        free.await
            .unwrap_or_else(|_| panic!("{what}: Der Arbeiter haengt fest"))
            .unwrap();
    };
    let discord = fake::start(1, 3, 5).await;
    discord.hard.store(true, Ordering::Relaxed);
    let api = Some(discord.url.clone());
    let manager = Manager::new(Arc::new(DiscordConnector { api }));
    let id = manager.create(new_bot(1)).unwrap().id;
    manager.start(&id).await.unwrap();
    wait(&manager, "Verbindung", |b| b.status == Status::Online).await;

    discord.closed.store(true, Ordering::Relaxed);
    discord.cut.send(0).unwrap();
    wait(&manager, "Ausfall", |b| b.status == Status::Reconnecting).await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    responsive("Ausfall").await;
    discord.closed.store(false, Ordering::Relaxed);
    let began = std::time::Instant::now();
    wait(&manager, "Rückkehr", |b| b.status == Status::Online).await;
    assert!(
        began.elapsed() < Duration::from_secs(25),
        "{:?}",
        began.elapsed()
    );

    // Auch wer genau im Ausfall stoppt, hinterlaesst nichts, was weiterlaeuft.
    discord.closed.store(true, Ordering::Relaxed);
    discord.cut.send(0).unwrap();
    wait(&manager, "zweiter Ausfall", |b| {
        b.status == Status::Reconnecting
    })
    .await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let stop = tokio::time::timeout(Duration::from_secs(20), manager.stop(&id));
    stop.await.expect("Stoppen haengt").unwrap();
    tokio::time::sleep(Duration::from_secs(1)).await;
    responsive("Stopp").await;
}

struct Folder(std::path::PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

async fn until(bots: &Bots, what: &str, done: impl Fn(&[BotView]) -> bool) -> Vec<BotView> {
    for _ in 0..600 {
        let all = bots.list().await;
        if done(&all) {
            return all;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{what}: {:#?}", bots.list().await);
}

fn kill(process: u32) {
    let process = process.to_string();
    let (program, arguments) = match cfg!(windows) {
        true => ("taskkill", ["/F", "/PID", &process]),
        false => ("kill", ["-s", "KILL", &process]),
    };
    let done = std::process::Command::new(program).args(arguments).output();
    assert!(done.unwrap().status.success());
}

fn online(bots: &[BotView]) -> usize {
    bots.iter().filter(|b| b.status == Status::Online).count()
}

#[tokio::test(flavor = "multi_thread")]
async fn bots_in_several_processes_look_like_one_program() {
    let name = format!("discord-bmi-{:?}", std::time::Instant::now());
    let name: String = name.chars().filter(|c| c.is_alphanumeric()).collect();
    let folder = Folder(std::env::temp_dir().join(name));
    std::fs::create_dir(&folder.0).unwrap();
    let file = folder.0.join("discord-bmi.db");
    let discord = fake::start(1, 2, 5).await;
    let start = || {
        let program = env!("CARGO_BIN_EXE_bot-manager").into();
        Fleet::start(file.clone(), 3, program, Some(discord.url.clone()))
    };
    let run = |fleet: Arc<Fleet>, id: String, what: &'static str| async move {
        let path = format!("/api/bots/{id}/{what}");
        let post = axum::http::Method::POST;
        let answer = fleet.pass_on(
            &id,
            post,
            &path,
            None,
            Default::default(),
            Default::default(),
        );
        assert!(answer.await.unwrap().status.is_success());
    };

    let fleet = start().await.unwrap();
    assert_eq!(fleet.processes().iter().flatten().count(), 3);
    let bots = Bots::from(fleet.clone());
    let mut ids = vec![];
    for n in 0..6 {
        ids.push(bots.create(new_bot(n)).await.unwrap().id);
    }
    let same = |all: &[BotView]| all.iter().map(|b| b.id.clone()).collect::<Vec<_>>();
    assert_eq!(same(&bots.list().await), ids);
    // Das Token liegt in einem anderen Prozess und faellt trotzdem auf.
    let twice = bots.create(new_bot(2)).await;
    assert!(matches!(twice, Err(ManagerError::Conflict(_))));
    for id in &ids[..5] {
        run(fleet.clone(), id.clone(), "start").await;
    }
    until(&bots, "alle online", |all| online(all) == 5).await;
    bots.delete(&ids[0]).await.unwrap();
    assert_eq!(bots.delete(&ids[0]).await, Err(ManagerError::NotFound));

    // Das Dashboard merkt davon nichts.
    let auth = Auth::open(&file).unwrap();
    // Sonst fragt das neue Passwort einen fremden Dienst nach Datenlecks.
    let db = bot_manager::state::connect(&file).unwrap();
    db.execute("UPDATE policy SET leaked = 0", []).unwrap();
    drop(db);
    let password = "nur dieser Test".to_owned();
    let session = auth.set_up("Chef".into(), password).await.unwrap();
    let access = web::Access::new(auth, None).unwrap();
    let monitor = Monitor::open(&file, bots.clone(), uptime::discord(), None).unwrap();
    let page = web::status_page(monitor.clone(), access.clone());
    let app = web::router(bots.clone(), access, monitor);
    let call = |method: &str, path: &str, tag: &str, body: String| {
        let req = Request::builder().method(method).uri(path);
        let req = req.header("host", "127.0.0.1:9090");
        let req = req.header("cookie", format!("bmi_session={session}"));
        let req = req.header("content-type", "application/json");
        let req = req.header("if-none-match", tag).body(Body::from(body));
        let app = app.clone();
        async move {
            let res = app.oneshot(req.unwrap()).await.unwrap();
            let (parts, body) = res.into_parts();
            let body = axum::body::to_bytes(body, usize::MAX).await.unwrap();
            let body: Value = serde_json::from_slice(&body).unwrap_or_default();
            (parts.status.as_u16(), parts.headers, body)
        }
    };
    let own = format!("/api/bots/{}", ids[3]);
    let new = json!({"name": "Neu", "modules": ["ping", "giveaway", "music"], "rules": ""});
    let (status, _, bot) = call("PUT", &own, "", new.to_string()).await;
    assert_eq!((status, &bot["name"]), (200, &json!("Neu")));
    let (_, _, history) = call("GET", "/api/history", "", String::new()).await;
    assert_eq!(history[0]["bot"], "Bot 3");
    let token = json!({ "token": TOKEN.replace('N', "4") }).to_string();
    let path = format!("/api/bots/{}/token", ids[5]);
    assert_eq!(call("PUT", &path, "", token).await.0, 409);
    // Das Protokoll liegt beim Arbeiter und ist trotzdem zu sehen.
    let (status, _, log) = call("GET", &format!("{own}/log"), "", String::new()).await;
    let entries = log["entries"].as_array().unwrap();
    assert!(status == 200 && !entries.is_empty(), "{log}");
    // Auch ein Gast mit einem Link kommt beim Arbeiter an und sieht nur die Musik.
    let all = until(&bots, "Server von Neu", |all| {
        let bot = all.iter().find(|bot| bot.id == ids[3]).unwrap();
        bot.status == Status::Online && !bot.servers.is_empty()
    });
    let all = all.await;
    let server = &all.iter().find(|bot| bot.id == ids[3]).unwrap().servers[0];
    // Die Aufträge gehen durch das Dashboard bis zum getrennten Bot-Prozess.
    let music = format!("{own}/servers/{}/music", server.id);
    let (status, _, state) = call("GET", &music, "", String::new()).await;
    assert_eq!(status, 200, "{state}");
    assert_eq!(state["recent"], json!([]));
    assert_eq!(state["playlists"], json!([]));
    assert_eq!(state["reconnecting"], false);
    for (order, expected) in [
        (json!({"action": "forget"}), 200),
        (json!({"action": "keep", "name": "leer"}), 409),
        (json!({"action": "drop", "name": "fehlt"}), 409),
        (json!({"action": "list", "name": "fehlt"}), 409),
        (
            json!({"action": "recent", "number": 1, "title": "weg"}),
            409,
        ),
    ] {
        let (status, _, reply) = call("POST", &music, "", order.to_string()).await;
        assert_eq!(status, expected, "{order} → {reply}");
    }
    let queue = format!("{own}/servers/{}/queue", server.id);
    let link = json!({"name": "Party", "level": "steer", "days": 1}).to_string();
    let (status, _, made) = call("POST", &queue, "", link).await;
    assert_eq!(status, 200, "{made}");
    let guest = |order: Option<Value>| {
        let method = if order.is_some() { "POST" } else { "GET" };
        let req = Request::builder().method(method).uri("/queue.json");
        let req = req.header("x-bmi-queue", made["key"].as_str().unwrap());
        let req = req.header("content-type", "application/json");
        let body = order.map_or(Body::empty(), |order| Body::from(order.to_string()));
        let sent = page.clone().oneshot(req.body(body).unwrap());
        async move {
            let res = sent.await.unwrap();
            let (status, head) = (res.status().as_u16(), res.headers().clone());
            let body = axum::body::to_bytes(res.into_body(), usize::MAX).await;
            let body: Value = serde_json::from_slice(&body.unwrap()).unwrap();
            (status, head, body)
        }
    };
    let (status, head, seen) = guest(None).await;
    assert_eq!((status, &seen["bot"]), (200, &json!("Neu")), "{seen}");
    assert_eq!(head["cache-control"], "no-store");
    assert_eq!(
        (&seen["connected"], &seen["waiting"]),
        (&json!(false), &json!(0))
    );
    assert!(!seen.to_string().contains(&server.name) && seen.get("channels").is_none());
    for key in ["recent", "playlists", "source"] {
        assert!(seen.get(key).is_none());
    }
    let (status, _, why) = guest(Some(json!({"action": "play", "query": "Lied"}))).await;
    assert_eq!(status, 409);
    assert!(why["error"].as_str().unwrap().contains("Sprachkanal"));
    let (status, _, why) = guest(Some(json!({"action": "skip"}))).await;
    assert_eq!((status, why["error"].is_string()), (409, true));

    let wrong = call("PUT", &path, "", "{".into()).await;
    assert_eq!(
        (wrong.0, &wrong.2["error"]),
        (400, &json!("Ungültige JSON-Daten."))
    );
    assert_eq!(call("POST", &path, "", String::new()).await.0, 405);
    // Der Weg darf im anderen Prozess nicht bei einem fremden Bot enden.
    for up in [
        r"..\..\..\..\",
        "../../../../",
        "%2e%2e/%2E./.%2e/../",
        "%2e%2e%2f..%5c..%5c..%5c",
    ] {
        let path = format!("{own}/servers/1/sounds/{up}{}", ids[4]);
        assert_eq!(
            call("DELETE", &path, "", String::new()).await.0,
            400,
            "{up}"
        );
        let delete = axum::http::Method::DELETE;
        let answer = fleet.pass_on(
            &ids[3],
            delete,
            &path,
            None,
            Default::default(),
            Default::default(),
        );
        // Auch ohne die Pruefung davor geht hoechstens der eigene Weg durch.
        assert!(!answer.await.is_ok_and(|a| a.status.is_success()), "{up}");
    }
    assert_eq!(bots.list().await.len(), 5);
    let sounds = format!("{own}/servers/1/sounds");
    assert_eq!(call("GET", &sounds, "", "x".into()).await.0, 413);
    let much = "x".repeat(100_000);
    assert_eq!(call("PUT", &own, "", much).await.0, 413);
    let nobody = call("POST", "/api/bots/nix/start", "", String::new()).await;
    assert_eq!(nobody.0, 404);
    let (status, head, all) = call("GET", "/api/bots", "", String::new()).await;
    assert_eq!((status, all.as_array().unwrap().len()), (200, 5));
    let tag = head["etag"].to_str().unwrap().to_owned();
    let (status, _, _) = call("GET", "/api/bots", &tag, String::new()).await;
    assert_eq!(status, 304);

    // Ein abgestuerzter Prozess nimmt nur seine eigenen Bots mit und kommt wieder.
    let killed = fleet.processes()[1];
    kill(killed.unwrap());
    let all = until(&bots, "Absturz", |all| online(all) < 4).await;
    assert_eq!((all.len(), online(&all) >= 2), (5, true), "{all:#?}");
    until(&bots, "wieder da", |all| online(all) == 4).await;
    assert_ne!(fleet.processes()[1], killed);

    // Nach dem Beenden steht alles in der Datenbank, auch fuer einen einzelnen Prozess.
    bots.close().await;
    let api = Some(discord.url.clone());
    let manager = Manager::new(Arc::new(DiscordConnector { api }));
    manager.restore(file.clone()).await.unwrap();
    assert_eq!(same(&manager.list()), ids[1..]);
    let single = Bots::from(manager);
    until(&single, "ein Prozess", |all| online(all) == 4).await;
    single.close().await;
}
