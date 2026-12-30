//! HTTP- und Lebenszyklus-Tests ohne Netzwerk: Der Connector ist simuliert.

use std::{
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

use axum::{
    body::{to_bytes, Body},
    http::{header, Method, Request, StatusCode},
    Router,
};
use bot_manager::{
    auth::Auth,
    manager::{Connector, Exit, Manager, Session, Status, MODULES},
    release::{Lookup, News, Question},
    uptime::{self, Monitor},
    web,
};
use futures::{future::BoxFuture, FutureExt};
use serde_json::{json, Value};
use tower::ServiceExt;

/// Verhaelt sich je nach Botname unterschiedlich.
#[derive(Default)]
struct Fake {
    runs: AtomicUsize,
    active: Arc<AtomicUsize>,
    /// Hoechste Zahl gleichzeitiger Verbindungen.
    max_active: Arc<AtomicUsize>,
    /// Anzahl der Module je Lauf.
    modules: Mutex<Vec<usize>>,
    session: Mutex<Option<Session>>,
}

impl Connector for Fake {
    fn run(&self, s: Session) -> BoxFuture<'static, Exit> {
        let run = self.runs.fetch_add(1, Ordering::SeqCst);
        let config = s.bot.config();
        *self.session.lock().unwrap() = Some(s.clone());
        self.modules.lock().unwrap().push(config.modules.len());
        let active = self.active.clone();
        let max_active = self.max_active.clone();
        async move {
            match config.name.as_str() {
                "fatal" => return Exit::Fatal("Discord lehnt das Token ab.".into()),
                "panic" => panic!("Testpanik"),
                "wackelig" if run < 2 => return Exit::Retry("Netz weg".into()),
                "offline" => return Exit::Retry("Netz weg".into()),
                _ => {}
            }
            let now = active.fetch_add(1, Ordering::SeqCst) + 1;
            max_active.fetch_max(now, Ordering::SeqCst);
            s.update(|l| {
                l.status = Status::Online;
                l.error = None;
                l.username = Some("bot#1".into());
                l.guilds = Some(3);
            });
            s.cancelled().await;
            // Verspaetete Meldungen duerfen "stopped" nicht ueberschreiben.
            let late = s.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(30)).await;
                late.update(|l| l.status = Status::Online);
            });
            // Trennen dauert: Ein zu frueher Neustart wuerde sich ueberschneiden.
            tokio::time::sleep(Duration::from_millis(5)).await;
            active.fetch_sub(1, Ordering::SeqCst);
            Exit::Retry("Gestoppt".into())
        }
        .boxed()
    }
}

const PASSWORD: &str = "nur für die Tests";

fn login() -> Value {
    json!({"name": "Chef", "password": PASSWORD})
}

fn router(manager: Arc<Manager>, url: Option<&str>) -> Router {
    let monitor = Monitor::in_memory(manager.clone(), uptime::discord());
    let access = web::Access::new(Auth::in_memory(), url).unwrap();
    web::router(manager, access, monitor)
}

/// Dashboard, bei dem jede Anfrage von einem angemeldeten Gerät kommt.
async fn signed_in(manager: Arc<Manager>) -> Router {
    let app = router(manager, None);
    let req = request(Method::POST, "/api/setup", Some(login()));
    let cookie = cookie(app.clone().oneshot(req).await.unwrap()).0;
    app.layer(axum::middleware::map_request(
        move |mut req: Request<Body>| {
            req.headers_mut()
                .insert(header::COOKIE, cookie.parse().unwrap());
            async { req }
        },
    ))
}

/// Name und Wert zum Zurückschicken, dazu die Regeln für den Browser.
fn cookie(res: axum::response::Response) -> (String, String) {
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    let all = res.headers()[header::SET_COOKIE].to_str().unwrap();
    let (cookie, rules) = all.split_once("; ").unwrap();
    (cookie.to_owned(), rules.to_owned())
}

async fn app() -> (Router, Arc<Fake>, Arc<Manager>) {
    let fake = Arc::new(Fake::default());
    let manager = Manager::with_retry(fake.clone(), Duration::from_millis(20));
    (signed_in(manager.clone()).await, fake, manager)
}

/// Latenz und Zähler ändern sich von selbst.
fn without_pulse(mut bot: Value) -> Value {
    let pulse = bot.as_object_mut().unwrap().remove("pulse").unwrap();
    assert!(pulse["commands"].is_u64() && pulse["trouble"].is_u64());
    bot
}

fn first_presence() -> Value {
    json!({"status": "online", "every": 60, "song": false,
        "lines": [{"kind": "listening", "text": "/help"}]})
}

fn token(n: usize) -> String {
    format!("TESTTESTTESTTESTTESTTEST.GEHEIM.{n:030}")
}

fn request(method: Method, uri: &str, body: Option<Value>) -> Request<Body> {
    let b = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::HOST, "127.0.0.1:9090");
    match body {
        Some(v) => b
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(v.to_string())),
        None => b.body(Body::empty()),
    }
    .unwrap()
}

async fn send(app: &Router, req: Request<Body>) -> (StatusCode, String) {
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let body = to_bytes(res.into_body(), 1 << 20).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

async fn call(app: &Router, method: Method, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let (status, text) = send(app, request(method, uri, body)).await;
    assert!(!text.contains("GEHEIM"), "Token in Antwort: {text}");
    (status, serde_json::from_str(&text).unwrap_or(Value::Null))
}

async fn create(app: &Router, name: &str, n: usize) -> String {
    let body = json!({"name": name, "token": token(n), "modules": ["ping"], "rules": ""});
    let (status, v) = call(app, Method::POST, "/api/bots", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{v}");
    v["id"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn music_sources_reject_foreign_origins_and_private_links() {
    let (app, _, _) = app().await;
    let path = "/api/music/sources";
    let mut req = request(
        Method::PUT,
        path,
        Some(json!(["https://example.org/audio/"])),
    );
    req.headers_mut()
        .insert(header::ORIGIN, "https://example.org".parse().unwrap());
    assert_eq!(send(&app, req).await.0, StatusCode::FORBIDDEN);
    for bad in [
        json!(["https://example.org/?token=GEHEIM"]),
        json!(["http://localhost/"]),
        json!({"url":"GEHEIM"}),
    ] {
        let (status, response) = call(&app, Method::PUT, path, Some(bad)).await;
        assert!(matches!(
            status,
            StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY
        ));
        assert!(response["error"].is_string());
    }
}

/// Wartet, bis der einzige Bot den Status erreicht. Die Grenze ist großzügig, weil
/// ausgelastete Rechner lange brauchen.
async fn wait_for(app: &Router, status: &str) -> Value {
    for _ in 0..4000 {
        let (_, v) = call(app, Method::GET, "/api/bots", None).await;
        if v[0]["status"] == status {
            return v[0].clone();
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("Status {status} nicht erreicht");
}

#[tokio::test]
async fn full_lifecycle() {
    let (app, fake, _) = app().await;
    assert_eq!(
        call(&app, Method::GET, "/api/bots", None).await.1,
        json!([])
    );

    let body = json!({"name": " Mein Bot ", "token": token(1), "modules": ["rules", "ping", "ping"], "rules": "Seid nett"});
    let (status, v) = call(&app, Method::POST, "/api/bots", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED);
    let id = v["id"].as_str().unwrap().to_owned();
    // Exakt der Vertrag: optionale Felder fehlen, statt null zu sein.
    assert_eq!(
        without_pulse(v),
        json!({"id": id, "level": "owner", "name": "Mein Bot", "modules": ["ping", "rules"], "rules": "Seid nett", "status": "stopped", "has_token": true, "has_ai_key": false, "servers": [], "presence": first_presence()})
    );

    let path = |action: &str| format!("/api/bots/{id}{action}");
    let (status, _) = call(&app, Method::POST, &path("/start"), None).await;
    assert_eq!(status, StatusCode::OK);
    // Doppelter Start erzeugt keine zweite Verbindung.
    call(&app, Method::POST, &path("/start"), None).await;
    let v = wait_for(&app, "online").await;
    assert_eq!(v["username"], "bot#1");
    assert_eq!(v["guilds"], 3);
    assert_eq!(fake.runs.load(Ordering::SeqCst), 1);

    let (status, v) = call(&app, Method::POST, &path("/stop"), None).await;
    assert_eq!((status, &v["status"]), (StatusCode::OK, &json!("stopped")));
    assert_eq!(fake.active.load(Ordering::SeqCst), 0);
    tokio::time::sleep(Duration::from_millis(60)).await;
    wait_for(&app, "stopped").await;

    // Loeschen trennt auch einen laufenden Bot.
    call(&app, Method::POST, &path("/start"), None).await;
    wait_for(&app, "online").await;
    let (status, _) = call(&app, Method::DELETE, &path(""), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(fake.active.load(Ordering::SeqCst), 0);
    assert_eq!(
        call(&app, Method::GET, "/api/bots", None).await.1,
        json!([])
    );
    let (status, v) = call(&app, Method::POST, &path("/start"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(v["error"].is_string());
}

#[tokio::test]
async fn the_log_tells_what_happened_to_a_bot() {
    let (app, _, _) = app().await;
    let id = create(&app, "fatal", 1).await;
    let other = create(&app, "ruhig", 2).await;
    let log = format!("/api/bots/{id}/log");
    call(&app, Method::POST, &format!("/api/bots/{id}/start"), None).await;
    let bot = wait_for(&app, "error").await;
    assert!(bot["pulse"]["trouble"].as_u64() > Some(0), "{bot}");

    let (status, v) = call(&app, Method::GET, &log, None).await;
    assert_eq!((status, &v["detailed"]), (StatusCode::OK, &Value::Null));
    let entries = v["entries"].as_array().unwrap();
    let error = entries.iter().find(|e| e["level"] == "error").unwrap();
    assert!(error["text"].as_str().unwrap().contains("Token"), "{error}");
    assert!(!v.to_string().contains(&token(1)));
    let (_, all) = call(&app, Method::GET, "/api/trouble", None).await;
    let all = all.as_array().unwrap();
    assert!(!all.is_empty() && all.iter().all(|e| e["bot"] == id.as_str()));
    let (_, more) = call(&app, Method::GET, "/api/activity", None).await;
    let more = more.as_array().unwrap();
    assert!(more.len() > all.len() && more.iter().any(|e| e["level"] == "info"));
    let (_, quiet) = call(&app, Method::GET, &format!("/api/bots/{other}/log"), None).await;
    let loud = |e: &Value| e["level"] == "error" || e["level"] == "warn";
    assert!(!quiet["entries"].as_array().unwrap().iter().any(loud));

    for (minutes, expected) in [(15, 200), (0, 200), (61, 400)] {
        let body = Some(json!({ "minutes": minutes }));
        let (status, v) = call(&app, Method::PUT, &log, body).await;
        assert_eq!(status.as_u16(), expected, "{minutes}");
        assert_eq!(v["detailed"].is_u64(), minutes == 15);
    }
    let (status, _) = call(&app, Method::DELETE, &log, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, v) = call(&app, Method::GET, &log, None).await;
    assert!(v["entries"].as_array().unwrap().len() <= 1, "{v}");
    let (status, program) = call(&app, Method::GET, "/api/log", None).await;
    assert!(status == StatusCode::OK && program.is_array());
    let missing = call(&app, Method::GET, "/api/bots/x/log", None).await;
    assert_eq!(missing.0, StatusCode::NOT_FOUND);

    // Ohne Token gibt es nichts zu prüfen.
    let draft = Some(json!({"name": "Entwurf"}));
    let (_, v) = call(&app, Method::POST, "/api/bots", draft).await;
    let check = format!("/api/bots/{}/check", v["id"].as_str().unwrap());
    let (status, _) = call(&app, Method::POST, &check, None).await;
    assert_eq!(status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn failures_are_reported() {
    for (name, expected) in [
        ("fatal", "Discord lehnt das Token ab."),
        ("panic", "Interner Fehler im Bot."),
    ] {
        let (app, fake, _) = app().await;
        let id = create(&app, name, 1).await;
        call(&app, Method::POST, &format!("/api/bots/{id}/start"), None).await;
        assert_eq!(wait_for(&app, "error").await["error"], expected);
        tokio::time::sleep(Duration::from_millis(60)).await;
        assert_eq!(fake.runs.load(Ordering::SeqCst), 1, "kein Wiederholen");
        // Nach einem Fehler ist ein neuer Start moeglich.
        call(&app, Method::POST, &format!("/api/bots/{id}/start"), None).await;
        wait_for(&app, "error").await;
        assert_eq!(fake.runs.load(Ordering::SeqCst), 2);
    }
}

#[tokio::test]
async fn reconnects_after_transient_errors() {
    let fake = Arc::new(Fake::default());
    // Lang genug, um den Zustand dazwischen sicher zu sehen.
    let app = signed_in(Manager::with_retry(
        fake.clone(),
        Duration::from_millis(500),
    ))
    .await;
    let id = create(&app, "wackelig", 1).await;
    call(&app, Method::POST, &format!("/api/bots/{id}/start"), None).await;
    assert_eq!(wait_for(&app, "reconnecting").await["error"], "Netz weg");
    assert!(wait_for(&app, "online").await.get("error").is_none());
    assert_eq!(fake.runs.load(Ordering::SeqCst), 3);
}

#[tokio::test]
async fn stop_interrupts_retry_wait() {
    let fake = Arc::new(Fake::default());
    let app = signed_in(Manager::with_retry(fake, Duration::from_secs(600))).await;
    let id = create(&app, "offline", 1).await;
    call(&app, Method::POST, &format!("/api/bots/{id}/start"), None).await;
    wait_for(&app, "reconnecting").await;
    let stop = call(&app, Method::POST, "/api/bots/x/stop", None).await;
    assert_eq!(stop.0, StatusCode::NOT_FOUND);
    let path = format!("/api/bots/{id}/stop");
    let stop = call(&app, Method::POST, &path, None);
    let (_, v) = tokio::time::timeout(Duration::from_secs(20), stop)
        .await
        .unwrap();
    assert_eq!(v["status"], "stopped");
    assert!(v.get("error").is_none());
}

#[tokio::test]
async fn several_bots_run_independently() {
    let (app, fake, manager) = app().await;
    let a = create(&app, "a", 1).await;
    let b = create(&app, "b", 2).await;
    for id in [&a, &b] {
        call(&app, Method::POST, &format!("/api/bots/{id}/start"), None).await;
    }
    wait_for(&app, "online").await;
    call(&app, Method::POST, &format!("/api/bots/{a}/stop"), None).await;
    let (_, v) = call(&app, Method::GET, "/api/bots", None).await;
    assert_eq!(v[0]["status"], "stopped");
    assert_eq!(v[1]["status"], "online");
    manager.stop_all().await;
    assert_eq!(fake.active.load(Ordering::SeqCst), 0);
}

async fn put(app: &Router, id: &str, body: Value) -> (StatusCode, Value) {
    call(app, Method::PUT, &format!("/api/bots/{id}"), Some(body)).await
}

#[tokio::test]
async fn update_reconnects_running_bot_only_for_module_changes() {
    let (app, fake, _) = app().await;
    let id = create(&app, "alt", 1).await;
    call(&app, Method::POST, &format!("/api/bots/{id}/start"), None).await;
    wait_for(&app, "online").await;

    let mut all: Vec<&str> = MODULES.to_vec();
    all.reverse();
    let body = json!({"name": " neu ", "modules": all, "rules": " Seid nett "});
    let (status, v) = put(&app, &id, body).await;
    assert_eq!(status, StatusCode::OK, "{v}");
    assert_eq!(v["id"], id);
    assert_eq!(v["name"], "neu");
    assert_eq!(v["modules"], json!(MODULES.to_vec()));
    assert_eq!(v["rules"], "Seid nett");
    assert_ne!(v["status"], "stopped");
    let v = wait_for(&app, "online").await;
    assert_eq!(v["rules"], "Seid nett");
    // Der neue Lauf sieht die neuen Module, der alte war vorher getrennt.
    assert_eq!(*fake.modules.lock().unwrap(), [1, MODULES.len()]);
    assert_eq!(fake.max_active.load(Ordering::SeqCst), 1);

    // Name und Regeln wirken ohne Neuverbindung, auch bei anderer Modulreihenfolge.
    let body = json!({"name": "neuer", "modules": MODULES.to_vec(), "rules": ""});
    let (_, v) = put(&app, &id, body).await;
    assert_eq!((&v["name"], &v["rules"]), (&json!("neuer"), &json!("")));
    assert_eq!(v["status"], "online");
    assert_eq!(fake.runs.load(Ordering::SeqCst), 2);

    // Das Token gehoert weiter zu diesem Bot.
    let same = json!({"name": "x", "token": token(1)});
    let (status, _) = call(&app, Method::POST, "/api/bots", Some(same)).await;
    assert_eq!(status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn update_does_not_start_idle_bots() {
    let (app, fake, _) = app().await;
    let id = create(&app, "fatal", 1).await;
    let body = |modules: &[&str]| json!({"name": "fatal", "modules": modules, "rules": ""});
    let (_, v) = put(&app, &id, body(&["poll"])).await;
    assert_eq!(v["status"], "stopped");
    assert_eq!(fake.runs.load(Ordering::SeqCst), 0);

    call(&app, Method::POST, &format!("/api/bots/{id}/start"), None).await;
    wait_for(&app, "error").await;
    let (_, v) = put(&app, &id, body(&["moderation"])).await;
    assert_eq!(v["status"], "error");
    assert_eq!(v["modules"], json!(["moderation"]));
    assert_eq!(fake.runs.load(Ordering::SeqCst), 1);
}

/// Auch ein Bot, der gerade auf den naechsten Versuch wartet, uebernimmt sofort.
#[tokio::test]
async fn update_interrupts_retry_wait() {
    let fake = Arc::new(Fake::default());
    let app = signed_in(Manager::with_retry(fake, Duration::from_secs(600))).await;
    let id = create(&app, "offline", 1).await;
    call(&app, Method::POST, &format!("/api/bots/{id}/start"), None).await;
    wait_for(&app, "reconnecting").await;
    let body = json!({"name": "ok", "modules": ["poll"], "rules": ""});
    put(&app, &id, body).await;
    assert!(wait_for(&app, "online").await.get("error").is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn concurrent_updates_never_overlap_or_mix() {
    let (app, fake, _) = app().await;
    let id = create(&app, "0", 1).await;
    let start = format!("/api/bots/{id}/start");
    let stop = format!("/api/bots/{id}/stop");
    call(&app, Method::POST, &start, None).await;

    let updates = (0..30).map(|i| {
        let (app, id, start, stop) = (app.clone(), id.clone(), start.clone(), stop.clone());
        tokio::spawn(async move {
            let module = MODULES[i % MODULES.len()];
            // Alle Felder tragen dieselbe Kennung.
            let body = json!({"name": module, "modules": [module], "rules": module});
            let (status, v) = put(&app, &id, body).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(
                (&v["name"], &v["modules"][0]),
                (&json!(module), &json!(module))
            );
            if i % 5 == 0 {
                call(&app, Method::POST, &stop, None).await;
                call(&app, Method::POST, &start, None).await;
            }
        })
    });
    for r in futures::future::join_all(updates).await {
        r.unwrap();
    }
    let v = wait_for(&app, "online").await;
    assert_eq!(v["name"], v["rules"]);
    assert_eq!(v["modules"], json!([v["name"]]));
    assert_eq!(fake.max_active.load(Ordering::SeqCst), 1);
    assert_eq!(fake.active.load(Ordering::SeqCst), 1);

    // Loeschen gewinnt gegen gleichzeitige Aenderungen; nichts laeuft weiter.
    let path = format!("/api/bots/{id}");
    let body = json!({"name": "x", "modules": ["ping", "poll"], "rules": ""});
    tokio::join!(
        put(&app, &id, body.clone()),
        call(&app, Method::DELETE, &path, None)
    );
    assert_eq!(
        put(&app, &id, body).await.0,
        StatusCode::NOT_FOUND,
        "geloescht"
    );
    assert_eq!(fake.active.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn invalid_updates_change_nothing() {
    let (app, ..) = app().await;
    let id = create(&app, "alt", 1).await;
    let before = call(&app, Method::GET, "/api/bots", None).await.1;
    let valid = json!({"name": "x", "modules": ["poll"], "rules": ""});
    let with = |key: &str, value: Value| {
        let mut v = valid.clone();
        v[key] = value;
        v
    };
    let without = |key: &str| {
        let mut v = valid.clone();
        v.as_object_mut().unwrap().remove(key);
        v
    };
    for (expected, body) in [
        (400, with("name", json!(" "))),
        (400, with("name", json!("x".repeat(65)))),
        (400, with("modules", json!(["GEHEIM"]))),
        (400, with("rules", json!("x".repeat(4001)))),
        // Unvollstaendig oder mit Token: kein stilles Teilergebnis.
        (422, without("name")),
        (422, without("modules")),
        (422, without("rules")),
        (422, with("token", json!(token(2)))),
        (413, with("rules", json!("x".repeat(70_000)))),
    ] {
        let (status, v) = put(&app, &id, body).await;
        assert_eq!(status.as_u16(), expected, "{v}");
        assert!(v["error"].is_string());
    }
    assert_eq!(put(&app, "x", valid.clone()).await.0, StatusCode::NOT_FOUND);
    let mut foreign = request(Method::PUT, &format!("/api/bots/{id}"), Some(valid));
    foreign
        .headers_mut()
        .insert(header::ORIGIN, "http://evil.example".parse().unwrap());
    assert_eq!(send(&app, foreign).await.0, StatusCode::FORBIDDEN);
    assert_eq!(call(&app, Method::GET, "/api/bots", None).await.1, before);
}

#[tokio::test]
async fn invalid_input_is_rejected_without_echo() {
    let (app, ..) = app().await;
    let valid = json!({"name": "x", "token": token(1), "modules": ["ping"], "rules": ""});
    let with = |key: &str, value: Value| {
        let mut v = valid.clone();
        v[key] = value;
        v
    };
    for body in [
        with("name", json!("  ")),
        with("name", json!("x".repeat(65))),
        with("token", json!("GEHEIM")),
        with("token", json!(format!("{}\r\nX: GEHEIM", token(1)))),
        with("modules", json!(["ping", "GEHEIM"])),
        with("rules", json!("x".repeat(4001))),
    ] {
        let (status, v) = call(&app, Method::POST, "/api/bots", Some(body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(v["error"].is_string());
    }
    // Serde wuerde den falschen Wert zitieren.
    let body = with("modules", json!(token(1)));
    let (status, v) = call(&app, Method::POST, "/api/bots", Some(body)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(v["error"], "Ungültige JSON-Daten.");

    let big = with("rules", json!("x".repeat(70_000)));
    let (status, _) = call(&app, Method::POST, "/api/bots", Some(big)).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);

    create(&app, "eins", 1).await;
    let (status, _) = call(&app, Method::POST, "/api/bots", Some(valid)).await;
    assert_eq!(status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn foreign_hosts_and_origins_are_blocked() {
    let (app, ..) = app().await;
    let status = |method: Method, headers: &[(&'static str, &'static str)]| {
        let mut b = Request::builder().method(method).uri("/api/bots");
        for (k, v) in headers {
            b = b.header(*k, *v);
        }
        let app = app.clone();
        let req = b.body(Body::empty()).unwrap();
        async move { send(&app, req).await.0 }
    };
    let ok = ("host", "localhost:9090");
    assert_eq!(status(Method::GET, &[ok]).await, StatusCode::OK);
    assert_eq!(status(Method::GET, &[]).await, StatusCode::FORBIDDEN);
    for host in [
        "evil.example:9090",
        "127.0.0.1",
        "127.0.0.1:9090.evil.example",
    ] {
        assert_eq!(
            status(Method::GET, &[("host", host)]).await,
            StatusCode::FORBIDDEN
        );
    }
    for bad in [
        ("origin", "http://evil.example"),
        ("origin", "null"),
        ("origin", "http://127.0.0.1:8080"),
        ("sec-fetch-site", "cross-site"),
        ("sec-fetch-site", "same-site"),
    ] {
        assert_eq!(
            status(Method::POST, &[ok, bad]).await,
            StatusCode::FORBIDDEN,
            "{bad:?}"
        );
    }
    // Erlaubter Ursprung kommt durch den Schutz und scheitert erst am fehlenden JSON.
    let own = ("origin", "http://localhost:9090");
    assert_eq!(
        status(Method::POST, &[ok, own, ("sec-fetch-site", "same-origin")]).await,
        StatusCode::UNSUPPORTED_MEDIA_TYPE
    );
}

#[tokio::test]
async fn assets_and_fallbacks() {
    let (app, ..) = app().await;
    for (path, content_type) in [
        ("/", "text/html"),
        ("/app.css", "text/css"),
        ("/app.js", "text/javascript"),
        ("/inter.woff2", "font/woff2"),
        ("/space-grotesk.woff2", "font/woff2"),
    ] {
        let res = app
            .clone()
            .oneshot(request(Method::GET, path, None))
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK, "{path}");
        let got = res.headers()[header::CONTENT_TYPE].to_str().unwrap();
        assert!(got.starts_with(content_type), "{path}: {got}");
        assert!(res.headers().contains_key(header::CONTENT_SECURITY_POLICY));
    }
    let (status, v) = call(&app, Method::GET, "/nichts", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(v["error"].is_string());
    let (status, v) = call(&app, Method::PUT, "/api/bots", None).await;
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
    assert!(v["error"].is_string());
}

async fn set_token(app: &Router, id: &str, token: &str) -> (StatusCode, Value) {
    let body = json!({ "token": token });
    call(
        app,
        Method::PUT,
        &format!("/api/bots/{id}/token"),
        Some(body),
    )
    .await
}

/// Gleiche Form wie `token`, aber eine andere Discord-Identitaet.
fn other_identity(n: usize) -> String {
    format!("ANDEREANDEREANDEREANDERE.GEHEIM.{n:030}")
}

#[tokio::test]
async fn draft_becomes_a_running_bot_step_by_step() {
    let (app, fake, _) = app().await;
    let draft = json!({"name": "Entwurf"});
    let (status, v) = call(&app, Method::POST, "/api/bots", Some(draft.clone())).await;
    assert_eq!(status, StatusCode::CREATED);
    let id = v["id"].as_str().unwrap().to_owned();
    assert_eq!(
        without_pulse(v),
        json!({"id": id, "level": "owner", "name": "Entwurf", "modules": [], "rules": "", "status": "stopped", "has_token": false, "has_ai_key": false, "servers": [], "presence": first_presence()})
    );
    // Entwuerfe ohne Token gelten nicht als doppelt.
    let (status, _) = call(&app, Method::POST, "/api/bots", Some(draft)).await;
    assert_eq!(status, StatusCode::CREATED);

    let start = format!("/api/bots/{id}/start");
    let (status, v) = call(&app, Method::POST, &start, None).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(v["error"].as_str().unwrap().contains("kein Token"), "{v}");
    let (_, v) = call(&app, Method::GET, "/api/bots", None).await;
    assert_eq!(v[0]["status"], "stopped");
    assert!(v[0].get("error").is_none());

    let body = json!({"name": "Entwurf", "modules": ["poll"], "rules": ""});
    let (_, v) = put(&app, &id, body).await;
    assert_eq!(
        (&v["has_token"], &v["status"]),
        (&json!(false), &json!("stopped"))
    );
    assert_eq!(fake.runs.load(Ordering::SeqCst), 0);

    let (status, v) = set_token(&app, &id, &token(1)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        (&v["has_token"], &v["status"], &v["modules"]),
        (&json!(true), &json!("stopped"), &json!(["poll"]))
    );
    call(&app, Method::POST, &start, None).await;
    wait_for(&app, "online").await;
}

#[tokio::test]
async fn token_changes_are_validated() {
    let (app, ..) = app().await;
    let id = create(&app, "a", 1).await;
    create(&app, "b", 2).await;
    let before = call(&app, Method::GET, "/api/bots", None).await.1;
    assert_eq!(set_token(&app, &id, "GEHEIM").await.0, 400);
    assert_eq!(set_token(&app, &id, "").await.0, 400);
    assert_eq!(set_token(&app, &id, &token(2)).await.0, 409);
    assert_eq!(set_token(&app, "x", &token(3)).await.0, 404);
    let path = format!("/api/bots/{id}/token");
    for body in [
        json!({}),
        json!({ "token": null }),
        json!({"token": token(3), "x": 1}),
    ] {
        assert_eq!(call(&app, Method::PUT, &path, Some(body)).await.0, 422);
    }
    // Beim Anlegen ist nur ein fehlendes Token erlaubt, kein leeres.
    for (value, expected) in [(json!(""), 400), (json!(null), 422)] {
        let body = json!({"name": "x", "token": value});
        let (status, _) = call(&app, Method::POST, "/api/bots", Some(body)).await;
        assert_eq!(status, expected);
    }
    assert_eq!(call(&app, Method::GET, "/api/bots", None).await.1, before);

    // Das eigene Token ist kein Duplikat, das ersetzte wird wieder frei.
    assert_eq!(set_token(&app, &id, &token(1)).await.0, 200);
    assert_eq!(set_token(&app, &id, &token(3)).await.0, 200);
    create(&app, "c", 1).await;

    call(&app, Method::POST, &format!("/api/bots/{id}/start"), None).await;
    wait_for(&app, "online").await;
    assert_eq!(set_token(&app, &id, &token(4)).await.0, 409);
    wait_for(&app, "online").await;
}

#[tokio::test]
async fn token_can_be_replaced_after_an_error() {
    let (app, ..) = app().await;
    let id = create(&app, "fatal", 1).await;
    call(&app, Method::POST, &format!("/api/bots/{id}/start"), None).await;
    wait_for(&app, "error").await;
    let (status, v) = set_token(&app, &id, &token(2)).await;
    assert_eq!((status, &v["status"]), (StatusCode::OK, &json!("stopped")));
    assert!(v.get("error").is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn concurrent_token_changes_never_duplicate() {
    let (app, ..) = app().await;
    let mut ids = Vec::new();
    for _ in 0..20 {
        let draft = Some(json!({"name": "x"}));
        let (_, v) = call(&app, Method::POST, "/api/bots", draft).await;
        ids.push(v["id"].as_str().unwrap().to_owned());
    }
    let tasks = ids.into_iter().map(|id| {
        let app = app.clone();
        tokio::spawn(async move { set_token(&app, &id, &token(1)).await.0 })
    });
    let results = futures::future::join_all(tasks).await;
    let ok = results.into_iter().filter(|r| *r.as_ref().unwrap() == 200);
    assert_eq!(ok.count(), 1);
}

#[tokio::test]
async fn servers_follow_discord_and_stay_with_their_identity() {
    let (app, fake, _) = app().await;
    let id = create(&app, "a", 1).await;
    let start = format!("/api/bots/{id}/start");
    let stop = format!("/api/bots/{id}/stop");
    call(&app, Method::POST, &start, None).await;
    wait_for(&app, "online").await;
    let session = || fake.session.lock().unwrap().clone().unwrap();
    let server = |id: &str, name: &str, on: bool| json!({"id": id, "name": name, "available": on});

    const BIG: u64 = 1_234_567_890_123_456_789;
    let s = session();
    s.identify(1);
    s.update(|l| {
        l.application_id = Some("42".into());
        l.guilds_ready((0, 1), [(1, None), (2, None), (BIG, Some("Groß".into()))]);
        l.guild_available(1, "Eins".into());
        l.guild_renamed(1, "Eins neu".into());
    });
    // Server 2 zaehlt mit, hat aber noch keinen bekannten Namen.
    let v = wait_for(&app, "online").await;
    assert_eq!(
        (&v["guilds"], &v["application_id"]),
        (&json!(3), &json!("42"))
    );
    let big = "1234567890123456789";
    assert_eq!(
        v["servers"],
        json!([server("1", "Eins neu", true), server(big, "Groß", true)])
    );

    s.update(|l| {
        l.guild_unavailable(1);
        l.guild_removed(BIG);
    });
    let v = wait_for(&app, "online").await;
    assert_eq!(v["servers"], json!([server("1", "Eins neu", false)]));
    assert_eq!(v["guilds"], 2);

    // Getrennt: letzter bekannter Stand, aber nicht verfuegbar.
    s.update(|l| l.guild_available(1, "Eins".into()));
    let (_, v) = call(&app, Method::POST, &stop, None).await;
    let known = json!([server("1", "Eins", false)]);
    assert_eq!(v["servers"], known);
    assert_eq!(v["application_id"], "42");
    assert!(v.get("guilds").is_none());

    // Zurueckgesetztes Token desselben Discord-Bots.
    assert_eq!(set_token(&app, &id, &token(2)).await.1["servers"], known);
    // Anderer Discord-Bot: nichts geht ueber, auch nicht vom alten Lauf.
    let (_, mut v) = set_token(&app, &id, &other_identity(1)).await;
    s.update(|l| l.guild_available(1, "Eins".into()));
    assert_eq!(v["servers"], json!([]));
    for key in ["application_id", "username", "guilds"] {
        assert!(v.get(key).is_none(), "{key}");
    }
    let (_, list) = call(&app, Method::GET, "/api/bots", None).await;
    // Was das Konto darf, steht nur in der Liste.
    v["level"] = json!("owner");
    assert_eq!(list[0], v);

    // Massgeblich ist am Ende die von Discord bestaetigte Nutzer-ID.
    call(&app, Method::POST, &start, None).await;
    wait_for(&app, "online").await;
    let s = session();
    s.identify(7);
    s.update(|l| l.guild_available(5, "Fünf".into()));
    s.identify(7);
    let v = wait_for(&app, "online").await;
    assert_eq!(v["servers"], json!([server("5", "Fünf", true)]));
    s.identify(8);
    assert_eq!(wait_for(&app, "online").await["servers"], json!([]));
}

/// Datenbank in einem eigenen Ordner, der mit dem Test verschwindet. Zuerst anlegen:
/// Unter Windows geht das erst, wenn sie niemand mehr offen hat.
struct TempFile(std::path::PathBuf);

impl std::ops::Deref for TempFile {
    type Target = std::path::PathBuf;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.0.parent().unwrap());
    }
}

fn temp_file(name: &str) -> TempFile {
    let id = format!(
        "discord-bmi-{name}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    );
    let dir = std::env::temp_dir().join(id.replace(['(', ')'], ""));
    std::fs::create_dir_all(&dir).unwrap();
    TempFile(dir.join("discord-bmi.db"))
}

/// Steht der Text irgendwo in der Datenbank oder ihren Begleitdateien?
fn stored(file: &std::path::Path, text: &str) -> bool {
    let files = std::fs::read_dir(file.parent().unwrap()).unwrap();
    files.into_iter().any(|entry| {
        let bytes = std::fs::read(entry.unwrap().path()).unwrap_or_default();
        bytes.windows(text.len()).any(|w| w == text.as_bytes())
    })
}

#[tokio::test]
async fn everything_survives_a_restart_and_running_bots_come_back() {
    let file = temp_file("restart");
    let (app1, fake, manager) = app().await;
    manager.restore(file.to_path_buf()).await.unwrap();
    let id = create(&app1, "bleibt", 1).await;
    create(&app1, "gestoppt", 2 << 10).await;
    let (status, _) = call(
        &app1,
        Method::POST,
        "/api/bots",
        Some(json!({"name": "Entwurf"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let body = json!({"name": "bleibt", "modules": ["music", "rules"], "rules": "Nett sein"});
    assert_eq!(put(&app1, &id, body).await.0, StatusCode::OK);
    call(&app1, Method::POST, &format!("/api/bots/{id}/start"), None).await;
    wait_for(&app1, "online").await;
    fake.session.lock().unwrap().clone().unwrap().identify(5);
    // Wie beim Beenden des Programms: trennen, aber den Wunsch „läuft“ behalten.
    manager.stop_all().await;
    manager.save().await;

    assert!(stored(&file, "Nett sein"), "nichts gespeichert");
    assert!(!stored(&file, "GEHEIM") && !stored(&file, "TESTTEST"));

    let (app2, fake, manager) = app().await;
    manager.restore(file.to_path_buf()).await.unwrap();
    let first = wait_for(&app2, "online").await;
    assert_eq!(
        (&first["id"], &first["rules"]),
        (&json!(id), &json!("Nett sein"))
    );
    assert_eq!(first["modules"], json!(["music", "rules"]));
    let (_, all) = call(&app2, Method::GET, "/api/bots", None).await;
    let list: Vec<_> = all.as_array().unwrap().iter().collect();
    assert_eq!(list.len(), 3);
    assert_eq!(
        (&list[1]["status"], &list[1]["has_token"]),
        (&json!("stopped"), &json!(true))
    );
    assert_eq!(list[2]["has_token"], false);
    assert_eq!(fake.runs.load(Ordering::SeqCst), 1);

    // Von Hand gestoppt bleibt gestoppt.
    call(&app2, Method::POST, &format!("/api/bots/{id}/stop"), None).await;
    manager.save().await;
    let (app3, fake, manager) = app().await;
    manager.restore(file.to_path_buf()).await.unwrap();
    let (_, all) = call(&app3, Method::GET, "/api/bots", None).await;
    assert_eq!(all[0]["status"], "stopped");
    assert_eq!(fake.runs.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a_change_that_cannot_be_saved_is_reported() {
    let file = temp_file("full");
    let (app, _, manager) = app().await;
    manager.restore(file.to_path_buf()).await.unwrap();
    create(&app, "a", 1).await;
    let other = rusqlite::Connection::open(&*file).unwrap();
    other
        .execute_batch("ALTER TABLE data RENAME TO weg")
        .unwrap();
    let body = json!({"name": "b"});
    let (status, v) = call(&app, Method::POST, "/api/bots", Some(body)).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(v["error"].as_str().unwrap().contains("nicht speichern"));
    assert!(!manager.save().await);

    // Sobald es wieder geht, kommt alles nach.
    other
        .execute_batch("ALTER TABLE weg RENAME TO data")
        .unwrap();
    assert!(manager.save().await);
    let count = "SELECT count(*) FROM bots";
    let count: i64 = other.query_row(count, [], |r| r.get(0)).unwrap();
    assert_eq!(count, 2);
    drop(other);
}

#[tokio::test]
async fn a_broken_state_file_is_kept_aside() {
    let file = temp_file("broken");
    std::fs::write(file.with_extension("json"), "{kaputt").unwrap();
    let (app, _, manager) = app().await;
    manager.restore(file.to_path_buf()).await.unwrap();
    // Schon die Antwort heißt, dass es gespeichert ist.
    create(&app, "neu", 1).await;
    let names: Vec<_> = std::fs::read_dir(file.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    let aside = names.iter().find(|n| n.contains(".defekt-")).unwrap();
    let old = std::fs::read_to_string(file.with_file_name(aside)).unwrap();
    assert_eq!(old, "{kaputt");
    let (app, _, second) = self::app().await;
    second.restore(file.to_path_buf()).await.unwrap();
    let (_, all) = call(&app, Method::GET, "/api/bots", None).await;
    assert_eq!(all[0]["name"], "neu");
}

#[tokio::test]
async fn sounds_need_a_known_server_and_a_valid_file() {
    let (app, fake, _) = app().await;
    let id = create(&app, "a", 1).await;
    let path = |server: &str| format!("/api/bots/{id}/servers/{server}/sounds");
    let raw = |uri: String, body: Vec<u8>| {
        let mut req = request(Method::PUT, &uri, None);
        *req.body_mut() = Body::from(body);
        req
    };
    for server in ["5", "0", "abc"] {
        let (status, _) = call(&app, Method::GET, &path(server), None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{server}");
    }
    let (status, _) = call(&app, Method::GET, &path("../x"), None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    call(&app, Method::POST, &format!("/api/bots/{id}/start"), None).await;
    wait_for(&app, "online").await;
    let s = fake.session.lock().unwrap().clone().unwrap();
    s.identify(1);
    s.update(|l| l.guild_available(5, "Fünf".into()));
    let (status, v) = call(&app, Method::GET, &path("5"), None).await;
    assert_eq!((status, v), (StatusCode::OK, json!([])));
    let (status, _) = call(&app, Method::GET, &path("6"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Ungültige Namen und leere Dateien legen nichts an.
    for name in ["play", "Gro%C3%9F", "..%2Fx", "a%20b"] {
        let (status, _) = send(&app, raw(format!("{}/{name}", path("5")), vec![1])).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{name}");
    }
    let (status, _) = send(&app, raw(format!("{}/ok", path("5")), vec![])).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let big = vec![0; 25 * 1024 * 1024 + 1];
    let (status, _) = send(&app, raw(format!("{}/ok", path("5")), big)).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    let mut foreign = raw(format!("{}/ok", path("5")), vec![1]);
    foreign
        .headers_mut()
        .insert(header::ORIGIN, "https://evil.example".parse().unwrap());
    assert_eq!(send(&app, foreign).await.0, StatusCode::FORBIDDEN);
    let (status, _) = call(&app, Method::DELETE, &format!("{}/ok", path("5")), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

/// Alles hier scheitert, bevor Discord gefragt wird.
#[tokio::test]
async fn settings_need_a_known_server_and_valid_data() {
    let (app, fake, _) = app().await;
    let id = create(&app, "a", 1).await;
    let path = |server: &str, rest: &str| format!("/api/bots/{id}/servers/{server}/{rest}");
    for server in ["5", "0", "abc"] {
        let (status, _) = call(&app, Method::GET, &path(server, "settings"), None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{server}");
    }
    call(&app, Method::POST, &format!("/api/bots/{id}/start"), None).await;
    wait_for(&app, "online").await;
    let s = fake.session.lock().unwrap().clone().unwrap();
    s.identify(1);
    s.update(|l| l.guild_available(5, "Fünf".into()));

    for (method, rest, body, expected) in [
        (Method::PUT, "settings/rules", json!({}), 404),
        (Method::PUT, "settings/feeds", json!({}), 404),
        (Method::PUT, "settings/music", json!({}), 400),
        (Method::PUT, "settings/custom", json!({}), 400),
        (
            Method::PUT,
            "settings/welcome",
            json!({"channel": "x"}),
            400,
        ),
        (Method::PUT, "settings/logs", json!({"off": "alles"}), 400),
        (
            Method::PUT,
            "settings/levels",
            json!({"rewards": [{"level": -1, "role": "1"}]}),
            400,
        ),
        (Method::POST, "feeds", json!({}), 422),
        (
            Method::POST,
            "feeds",
            json!({"kind": "x", "source": "a", "channel": "1"}),
            400,
        ),
        (
            Method::POST,
            "feeds",
            json!({"kind": "rss", "source": " ", "channel": "1"}),
            400,
        ),
        (Method::DELETE, "feeds/1", json!({}), 404),
        (Method::DELETE, "feeds/x", json!({}), 404),
    ] {
        let (status, v) = call(&app, method, &path("5", rest), Some(body)).await;
        assert_eq!(status.as_u16(), expected, "{rest}");
        assert!(v["error"].is_string(), "{rest}");
    }
    let mut foreign = request(Method::PUT, &path("5", "settings/logs"), Some(json!({})));
    foreign
        .headers_mut()
        .insert(header::ORIGIN, "https://evil.example".parse().unwrap());
    assert_eq!(send(&app, foreign).await.0, StatusCode::FORBIDDEN);
}

/// Auch das scheitert, bevor Discord gefragt wird.
#[tokio::test]
async fn actions_need_known_fields_a_module_and_a_running_bot() {
    let (app, fake, _) = app().await;
    let new = json!({"name": "a", "token": token(1), "rules": "",
        "modules": ["moderation", "rules", "games"]});
    let (_, v) = call(&app, Method::POST, "/api/bots", Some(new)).await;
    let id = v["id"].as_str().unwrap().to_owned();
    let path = |server: &str, key: &str| format!("/api/bots/{id}/servers/{server}/actions/{key}");
    call(&app, Method::POST, &format!("/api/bots/{id}/start"), None).await;
    wait_for(&app, "online").await;
    let s = fake.session.lock().unwrap().clone().unwrap();
    s.identify(1);
    s.update(|l| l.guild_available(5, "Fünf".into()));

    for (server, key, body, expected) in [
        ("6", "rules", json!({"channel": "1"}), 404),
        ("5", "eval", json!({}), 404),
        ("5", "speak", json!({"channel": "1", "text": "a"}), 409),
        ("5", "rules", json!([]), 422),
        ("5", "rules", json!({}), 400),
        ("5", "rules", json!({"channel": "x"}), 400),
        ("5", "rules", json!({"channel": "1", "token": "a"}), 400),
        ("5", "clear", json!({"channel": "1", "count": 5000}), 400),
        (
            "5",
            "timeout",
            json!({"member": "7", "length": "ewig"}),
            400,
        ),
        (
            "5",
            "message",
            json!({"channel": "1", "text": "a".repeat(3000)}),
            400,
        ),
    ] {
        let (status, v) = call(&app, Method::POST, &path(server, key), Some(body)).await;
        assert_eq!(status.as_u16(), expected, "{key} {v}");
        assert!(v["error"].is_string(), "{key}");
    }
    let body = json!({"channel": "1"});
    let mut foreign = request(Method::POST, &path("5", "rules"), Some(body.clone()));
    foreign
        .headers_mut()
        .insert(header::ORIGIN, "https://evil.example".parse().unwrap());
    assert_eq!(send(&app, foreign).await.0, StatusCode::FORBIDDEN);

    call(&app, Method::POST, &format!("/api/bots/{id}/stop"), None).await;
    let (status, v) = call(&app, Method::POST, &path("5", "quiz"), Some(body)).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(v["error"], "Der Bot läuft gerade nicht. Starte ihn zuerst.");
}

/// Fragt das echte Discord mit einem erfundenen Token ab:
/// `cargo test -- --ignored`
#[tokio::test]
#[ignore = "braucht Internet"]
async fn discord_rejects_bogus_token() {
    let app = signed_in(Manager::new(Arc::new(
        bot_manager::discord::DiscordConnector::default(),
    )))
    .await;
    let id = create(&app, "echt", 1).await;
    call(&app, Method::POST, &format!("/api/bots/{id}/start"), None).await;
    for _ in 0..100 {
        let (_, v) = call(&app, Method::GET, "/api/bots", None).await;
        if v[0]["status"] != "starting" {
            assert_eq!(v[0]["status"], "error", "{v}");
            assert_eq!(v[0]["error"], "Discord lehnt das Token ab.");
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("keine Antwort von Discord");
}

#[tokio::test]
async fn ai_key_is_stored_sealed_and_never_returned() {
    let file = temp_file("ki-schluessel");
    let (app, _, manager) = app().await;
    manager.restore(file.to_path_buf()).await.unwrap();
    let id = create(&app, "KI", 1).await;
    let path = format!("/api/bots/{id}/ai-key");
    let key = "sk-ant-GEHEIMGEHEIMGEHEIM";

    for (body, expected) in [
        (json!({"key": "kurz"}), StatusCode::BAD_REQUEST),
        (
            json!({"key": "mit leerzeichen dazwischen drin"}),
            StatusCode::BAD_REQUEST,
        ),
        (json!({"token": key}), StatusCode::UNPROCESSABLE_ENTITY),
    ] {
        let (status, v) = call(&app, Method::PUT, &path, Some(body)).await;
        assert_eq!(status, expected, "{v}");
        assert!(!v.to_string().contains("GEHEIM"));
    }
    let missing = "/api/bots/gibt-es-nicht/ai-key";
    let (status, _) = call(&app, Method::PUT, missing, Some(json!({"key": key}))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, v) = call(&app, Method::PUT, &path, Some(json!({"key": key}))).await;
    assert_eq!((status, &v["has_ai_key"]), (StatusCode::OK, &json!(true)));
    assert!(!v.to_string().contains("GEHEIM"));
    manager.save().await;
    assert!(!stored(&file, "GEHEIM"));
    {
        let (app, _, manager) = self::app().await;
        manager.restore(file.to_path_buf()).await.unwrap();
        let (_, v) = call(&app, Method::GET, "/api/bots", None).await;
        assert_eq!(v[0]["has_ai_key"], true);
    }

    let (_, v) = call(&app, Method::PUT, &path, Some(json!({"key": ""}))).await;
    assert_eq!(v["has_ai_key"], false);
}

#[tokio::test]
async fn presence_is_checked_saved_and_changed_without_reconnecting() {
    let file = temp_file("status");
    let (app, fake, manager) = app().await;
    manager.restore(file.to_path_buf()).await.unwrap();
    let id = create(&app, "Nova", 1).await;
    let path = format!("/api/bots/{id}/presence");
    let (_, v) = call(&app, Method::GET, "/api/bots", None).await;
    assert_eq!(v[0]["presence"], first_presence());

    call(&app, Method::POST, &format!("/api/bots/{id}/start"), None).await;
    wait_for(&app, "online").await;
    let runs = fake.runs.load(Ordering::SeqCst);
    let own = json!({"status": "idle", "every": 30, "song": true, "lines": [
        {"kind": "custom", "text": "Wartung um 20 Uhr"},
        {"kind": "streaming", "text": "Live", "url": "https://twitch.tv/nova"}]});
    let (status, v) = call(&app, Method::PUT, &path, Some(own.clone())).await;
    assert_eq!((status, &v["presence"]), (StatusCode::OK, &own));
    assert_eq!(v["status"], "online");
    assert_eq!(fake.runs.load(Ordering::SeqCst), runs);

    let mut bad = own.clone();
    bad["every"] = json!(1);
    let (status, _) = call(&app, Method::PUT, &path, Some(bad)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let missing = "/api/bots/gibt-es-nicht/presence";
    let (status, _) = call(&app, Method::PUT, missing, Some(own.clone())).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    manager.save().await;
    let (app, _, manager) = self::app().await;
    manager.restore(file.to_path_buf()).await.unwrap();
    let (_, v) = call(&app, Method::GET, "/api/bots", None).await;
    assert_eq!(v[0]["presence"], own);
}

#[tokio::test]
async fn profile_changes_are_refused_before_discord_is_asked() {
    let (app, _, _) = app().await;
    let (_, draft) = call(
        &app,
        Method::POST,
        "/api/bots",
        Some(json!({"name": "Entwurf"})),
    )
    .await;
    let path = format!("/api/bots/{}/profile", draft["id"].as_str().unwrap());
    for (method, body, expected) in [
        (Method::GET, None, StatusCode::CONFLICT),
        (
            Method::PUT,
            Some(json!({"username": "Nova"})),
            StatusCode::CONFLICT,
        ),
        (
            Method::PUT,
            Some(json!({"username": "x"})),
            StatusCode::BAD_REQUEST,
        ),
        (
            Method::PUT,
            Some(json!({"avatar": "https://example.org/a.png"})),
            StatusCode::BAD_REQUEST,
        ),
    ] {
        assert_eq!(call(&app, method, &path, body).await.0, expected);
    }
    // Größer als andere Anfragen erlaubt, aber nicht beliebig groß.
    for (size, expected) in [
        (1024 * 1024, StatusCode::CONFLICT),
        (25 * 1024 * 1024, StatusCode::PAYLOAD_TOO_LARGE),
    ] {
        let image = format!("data:image/png;base64,{}", "A".repeat(size));
        let body = Some(json!({ "banner": image }));
        assert_eq!(call(&app, Method::PUT, &path, body).await.0, expected);
    }
    let server = format!(
        "/api/bots/{}/servers/5/profile",
        draft["id"].as_str().unwrap()
    );
    let (status, _) = call(&app, Method::GET, &server, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn without_login_only_the_sign_in_page_is_reachable() {
    let app = router(Manager::new(Arc::new(Fake::default())), None);
    let (status, v) = call(&app, Method::GET, "/api/session", None).await;
    let legal = json!({"imprint": false, "privacy": false});
    let expected = json!({"signed_in": false, "accounts": false, "discord": false, "local": true,
        "length": 12, "passkeys": false, "mail": false, "legal": legal});
    assert_eq!((status, v), (StatusCode::OK, expected));
    for path in ["/", "/app.js", "/app.css", "/theme.js", "/favicon.ico"] {
        let (status, _) = call_raw(&app, path).await;
        assert_eq!(status, StatusCode::OK, "{path}");
    }
    let server = "/api/bots/a/servers/5";
    for (method, path) in [
        (Method::GET, "/api/bots".to_owned()),
        (Method::POST, "/api/bots".into()),
        (Method::DELETE, "/api/bots/a".into()),
        (Method::PUT, "/api/bots/a/token".into()),
        (Method::POST, "/api/bots/a/start".into()),
        (Method::GET, "/api/bots/a/profile".into()),
        (Method::GET, format!("{server}/settings")),
        (Method::PUT, format!("{server}/sounds/x")),
        (Method::GET, format!("{server}/actions")),
        (Method::POST, format!("{server}/actions/kick")),
        (Method::GET, "/api/music/sources".into()),
        (Method::GET, "/api/music/cookies".into()),
        (Method::PUT, "/api/music/cookies".into()),
        (Method::DELETE, "/api/music/cookies".into()),
        (Method::POST, "/api/music/cookies/test".into()),
        (Method::GET, "/api/logins".into()),
        (Method::POST, "/api/logins".into()),
        (Method::PUT, "/api/logins".into()),
        (Method::PUT, "/api/logins/x".into()),
        (Method::DELETE, "/api/logins/x".into()),
        (Method::POST, "/api/logins/x/test".into()),
        (Method::PUT, "/api/logins/x/places".into()),
        (Method::POST, "/api/logout".into()),
        (Method::POST, "/api/logout-all".into()),
        (Method::PUT, "/api/password".into()),
        (Method::PUT, "/api/name".into()),
        (Method::GET, "/api/users".into()),
        (Method::POST, "/api/invites".into()),
        (Method::GET, "/api/second".into()),
        (Method::PUT, "/api/second".into()),
        (Method::POST, "/api/second/off".into()),
        (Method::PUT, "/api/limits".into()),
        (Method::GET, "/api/history".into()),
        (Method::GET, "/api/groups".into()),
        (Method::POST, "/api/groups".into()),
        (Method::PUT, "/api/mailer".into()),
        (Method::GET, "/api/watchers".into()),
        (Method::GET, "/api/monitoring/checkmk".into()),
        (Method::GET, "/api/passkeys".into()),
        (Method::POST, "/api/passkeys".into()),
        (Method::GET, "/api/passkeys/new".into()),
        (Method::GET, "/api/seats".into()),
        (Method::GET, "/api/tastes".into()),
        (Method::PUT, "/api/tastes/look".into()),
        (Method::GET, "/api/system".into()),
        (Method::GET, "/api/trouble".into()),
        (Method::GET, "/api/activity".into()),
        (Method::GET, "/api/outside".into()),
        (Method::GET, "/api/outside/feeds/x".into()),
        (Method::GET, "/api/feeds".into()),
        (Method::POST, "/api/feeds".into()),
        (Method::PUT, "/api/contact".into()),
        (Method::POST, "/api/confirm".into()),
        (Method::POST, "/api/confirm/passkey".into()),
        (Method::PUT, "/api/bots/a/rights".into()),
        (Method::GET, "/api/me".into()),
        (Method::DELETE, "/api/me".into()),
        (Method::GET, "/api/legal".into()),
        (Method::PUT, "/api/legal".into()),
        (Method::POST, "/api/legal/draft".into()),
        (Method::GET, "/api/version".into()),
        (Method::GET, "/api/safety".into()),
        (Method::POST, "/api/safety".into()),
        (Method::PUT, "/api/safety".into()),
        (Method::GET, "/api/door".into()),
        (Method::PUT, "/api/door".into()),
        (Method::DELETE, "/api/door".into()),
        (Method::GET, "/api/offsite".into()),
        (Method::PUT, "/api/offsite".into()),
        (Method::GET, format!("{server}/members/7")),
        (Method::DELETE, format!("{server}/members/7")),
        (Method::GET, "/api/gibt-es-nicht".into()),
        (Method::GET, "/api/session/".into()),
        (Method::GET, "//api/bots".into()),
        (Method::GET, "/%61pi/bots".into()),
    ] {
        for cookies in [
            "",
            "bmi_session=",
            "bmi_session=abc",
            "x=1; __Host-bmi_session=abc",
        ] {
            let mut req = request(method.clone(), "/", Some(json!({"name": "a"})));
            *req.uri_mut() = path.parse().unwrap();
            req.headers_mut()
                .insert(header::COOKIE, cookies.parse().unwrap());
            let (status, _) = send(&app, req).await;
            // Was nicht zur Schnittstelle gehört, gibt es für niemanden.
            let expected = match path.starts_with("/api/") {
                true => StatusCode::UNAUTHORIZED,
                false => StatusCode::NOT_FOUND,
            };
            assert_eq!(status, expected, "{method} {path} {cookies}");
        }
    }
}

/// Der Sicherheitscheck und der Hinweis auf eine neue Version.
#[tokio::test]
async fn an_admin_sees_what_is_missing_and_what_is_new() {
    let manager = Manager::new(Arc::new(Fake::default()));
    let monitor = Monitor::in_memory(manager.clone(), uptime::discord());
    let auth = Auth::in_memory();
    let access = web::Access::new(auth, None).unwrap();
    let app = web::router(manager, access.clone(), monitor);
    let first = request(Method::POST, "/api/setup", Some(login()));
    let admin = cookie(app.clone().oneshot(first).await.unwrap()).0;
    let get = |path: &'static str| ask(&app, &admin, Method::GET, path, None);

    // Ohne Suche nach neuen Versionen fehlt nur dieser Teil.
    let (status, v) = get("/api/safety").await;
    assert_eq!((status, &v["release"]), (StatusCode::OK, &Value::Null));
    let checks = v["checks"].as_array().unwrap();
    let find = |title: &str| checks.iter().find(|c| c["title"] == title).unwrap();
    assert_eq!(find("Zweiter Faktor")["state"], "note");
    assert!(find("Zweiter Faktor")["text"]
        .as_str()
        .unwrap()
        .contains("Chef"));
    let own = env!("CARGO_PKG_VERSION");
    let (status, v) = get("/api/version").await;
    assert_eq!((status, &v["release"]), (StatusCode::OK, &Value::Null));
    assert_eq!(v["own"], own);
    assert_eq!(v["changes"][0]["version"], own);
    assert_eq!(get("/api/session").await.1["version"], own);

    let answer = r#"{"tag_name": "v999.1.0", "published_at": "2027-01-02T03:04:05Z", "html_url": "https://evil.example/"}"#;
    let lookup: Lookup = Arc::new(move |question| {
        let text = match question {
            Question::Latest => answer,
            Question::Changes(_) => "## 999.1.0 (2027-01-02)\n- Viel Neues\n",
        };
        async move { Some(text.to_owned()) }.boxed()
    });
    let news = News::new(access.auth.clone(), lookup);
    assert!(access.news.set(news).is_ok());
    let look = ask(&app, &admin, Method::POST, "/api/safety", None).await;
    assert_eq!(look.0, StatusCode::NO_CONTENT);
    let (_, v) = get("/api/safety").await;
    assert_eq!(v["release"]["latest"], "999.1.0");
    let link = v["release"]["link"].as_str().unwrap();
    assert!(link.starts_with("https://github.com/Der-Felix/") && link.ends_with("/v999.1.0"));
    assert_eq!(get("/api/session").await.1["newer"], "999.1.0");
    let (_, v) = get("/api/version").await;
    assert_eq!(v["release"]["news"][0]["items"], json!(["Viel Neues"]));

    // Ein Konto ohne Rechte liest die Aenderungen, vom Update erfaehrt es nichts.
    let invite = Some(json!({"admin": false, "bots": 1}));
    let (_, v) = ask(&app, &admin, Method::POST, "/api/invites", invite).await;
    let link = v["link"].as_str().unwrap();
    let token = link.split_once("#invite=").unwrap().1;
    let join = json!({"token": token, "name": "Anna", "password": "noch ein langer Satz"});
    let join = request(Method::POST, "/api/join", Some(join));
    let anna = cookie(app.clone().oneshot(join).await.unwrap()).0;
    let (status, v) = ask(&app, &anna, Method::GET, "/api/version", None).await;
    assert_eq!((status, &v["release"]), (StatusCode::OK, &Value::Null));
    assert_eq!(v["changes"][0]["version"], own);
    let (_, v) = ask(&app, &anna, Method::GET, "/api/session", None).await;
    assert_eq!((&v["version"], &v["newer"]), (&json!(own), &Value::Null));
    for method in [Method::GET, Method::POST] {
        let (status, _) = ask(&app, &anna, method, "/api/safety", None).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }

    let off = Some(json!({"on": false}));
    let done = ask(&app, &admin, Method::PUT, "/api/safety", off).await;
    assert_eq!(done.0, StatusCode::NO_CONTENT);
    assert_eq!(get("/api/session").await.1["newer"], Value::Null);
    assert_eq!(get("/api/safety").await.1["release"]["on"], false);
}

async fn call_raw(app: &Router, path: &str) -> (StatusCode, usize) {
    let res = app.clone().oneshot(request(Method::GET, path, None));
    let res = res.await.unwrap();
    let status = res.status();
    let body = to_bytes(res.into_body(), 1 << 20).await.unwrap();
    (status, body.len())
}

/// Anfrage von einem Gerät mit diesem Cookie.
async fn from(
    app: &Router,
    cookie: &str,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Option<String>) {
    let mut req = request(method, uri, body);
    req.headers_mut()
        .insert(header::COOKIE, cookie.parse().unwrap());
    let res = app.clone().oneshot(req).await.unwrap();
    let new = res.headers().get(header::SET_COOKIE);
    let new = new.map(|c| c.to_str().unwrap().split(';').next().unwrap().to_owned());
    (res.status(), new)
}

#[tokio::test]
async fn password_is_set_once_and_devices_can_be_signed_out() {
    let app = router(Manager::new(Arc::new(Fake::default())), None);
    let post = |path: &str, body| request(Method::POST, path, Some(body));
    for bad in [
        json!({"name": "Chef", "password": "kurz"}),
        json!({"password": PASSWORD}),
        json!({"name": "Chef", "password": PASSWORD, "x": 1}),
        json!([]),
    ] {
        let status = send(&app, post("/api/setup", bad)).await.0;
        assert!(status.is_client_error());
    }
    let password = login();
    let res = app.clone().oneshot(post("/api/setup", password.clone()));
    let (first, rules) = cookie(res.await.unwrap());
    assert_eq!(rules, "Path=/; Max-Age=604800; HttpOnly; SameSite=Strict");
    let again = json!({"name": "Chef", "password": "ein ganz anderes"});
    assert_eq!(
        send(&app, post("/api/setup", again.clone())).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        send(&app, post("/api/login", again)).await.0,
        StatusCode::UNAUTHORIZED
    );

    let res = app.clone().oneshot(post("/api/login", password.clone()));
    let second = cookie(res.await.unwrap()).0;
    let bots = |cookie: String| {
        let app = app.clone();
        async move { from(&app, &cookie, Method::GET, "/api/bots", None).await.0 }
    };
    assert_eq!(bots(first.clone()).await, StatusCode::OK);
    assert_eq!(bots(format!("a=b; {second}")).await, StatusCode::OK);

    let (status, new) = from(&app, &first, Method::POST, "/api/logout", None).await;
    assert_eq!(
        (status, new.as_deref()),
        (StatusCode::NO_CONTENT, Some("bmi_session="))
    );
    assert_eq!(bots(first).await, StatusCode::UNAUTHORIZED);
    assert_eq!(bots(second.clone()).await, StatusCode::OK);

    let wrong = json!({"old": "geraten 123", "new": "ein neues Passwort"});
    let (status, _) = from(&app, &second, Method::PUT, "/api/password", Some(wrong)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let right = json!({"old": PASSWORD, "new": "ein neues Passwort"});
    let (_, third) = from(&app, &second, Method::PUT, "/api/password", Some(right)).await;
    let third = third.unwrap();
    assert_eq!(bots(second).await, StatusCode::UNAUTHORIZED);
    assert_eq!(bots(third.clone()).await, StatusCode::OK);
    assert_eq!(
        send(&app, post("/api/login", password)).await.0,
        StatusCode::UNAUTHORIZED
    );

    let (status, _) = from(&app, &third, Method::POST, "/api/logout-all", None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(bots(third).await, StatusCode::UNAUTHORIZED);
}

/// Anfrage, wie Caddy sie von der Domain weiterreicht.
fn outside(path: &str, address: &str, body: Value) -> Request<Body> {
    let mut req = request(Method::POST, path, Some(body));
    let h = req.headers_mut();
    h.insert(header::HOST, "bots.example.org".parse().unwrap());
    h.insert(header::ORIGIN, "https://bots.example.org".parse().unwrap());
    h.insert("x-forwarded-for", address.parse().unwrap());
    req
}

#[tokio::test]
async fn own_domain_works_only_with_https_and_after_the_setup() {
    let manager = Manager::new(Arc::new(Fake::default()));
    let app = router(manager.clone(), Some("https://Bots.example.org/"));
    let password = login();
    let ip = "203.0.113.7";
    let (status, text) = send(&app, outside("/api/setup", ip, password.clone())).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(text.contains("SSH-Tunnel"));

    // Als lokal ausgegebene Anfragen aus dem Netz.
    for name in ["x-forwarded-for", "x-forwarded-host", "forwarded"] {
        let mut req = request(Method::POST, "/api/setup", Some(password.clone()));
        req.headers_mut().insert(name, "x".parse().unwrap());
        assert_eq!(send(&app, req).await.0, StatusCode::FORBIDDEN, "{name}");
    }
    let req = request(Method::POST, "/api/setup", Some(password.clone()));
    let local = cookie(app.clone().oneshot(req).await.unwrap()).0;

    let res = app
        .clone()
        .oneshot(outside("/api/login", ip, password.clone()));
    let res = res.await.unwrap();
    assert!(res.headers().contains_key("strict-transport-security"));
    let (own, rules) = cookie(res);
    assert!(own.starts_with("__Host-bmi_session="), "{own}");
    assert_eq!(
        rules,
        "Path=/; Max-Age=604800; HttpOnly; SameSite=Strict; Secure"
    );
    for (cookie, expected) in [
        (own, StatusCode::NO_CONTENT),
        (local, StatusCode::UNAUTHORIZED),
    ] {
        let mut req = outside("/api/logout", ip, json!({}));
        req.headers_mut()
            .insert(header::COOKIE, cookie.parse().unwrap());
        assert_eq!(send(&app, req).await.0, expected);
    }

    for (name, value) in [
        (header::ORIGIN, "http://bots.example.org"),
        (header::ORIGIN, "http://127.0.0.1:9090"),
        (header::ORIGIN, "https://böse.example"),
        (header::HOST, "bots.example.org:9090"),
        (header::HOST, "x.bots.example.org"),
    ] {
        let mut req = outside("/api/login", ip, password.clone());
        let value = axum::http::HeaderValue::from_bytes(value.as_bytes()).unwrap();
        req.headers_mut().insert(&name, value);
        assert_eq!(send(&app, req).await.0, StatusCode::FORBIDDEN, "{name}");
    }
    // Ohne eingetragene Domain bleibt alles von außen gesperrt.
    let closed = router(manager, None);
    let status = send(&closed, outside("/api/login", ip, password)).await.0;
    assert_eq!(status, StatusCode::FORBIDDEN);

    for bad in [
        "http://a.de",
        "a.de",
        "https://",
        "https://a.de/pfad",
        "https://a@b.de",
    ] {
        assert!(
            web::Access::new(Auth::in_memory(), Some(bad)).is_err(),
            "{bad}"
        );
    }
}

#[tokio::test]
async fn guessing_from_outside_does_not_lock_out_the_owner() {
    let manager = Manager::new(Arc::new(Fake::default()));
    let app = router(manager, Some("https://bots.example.org"));
    let password = login();
    let setup = request(Method::POST, "/api/setup", Some(password.clone()));
    assert_eq!(send(&app, setup).await.0, StatusCode::NO_CONTENT);
    let known = || outside("/api/login", "198.51.100.9", login());
    assert_eq!(send(&app, known()).await.0, StatusCode::NO_CONTENT);
    for n in 0..5 {
        // Die vorderen Adressen kann der Angreifer frei erfinden.
        let address = format!("10.0.0.{n}, 203.0.113.7");
        let guess = outside(
            "/api/login",
            &address,
            json!({"name": "chef", "password": "geraten 123"}),
        );
        assert_eq!(send(&app, guess).await.0, StatusCode::UNAUTHORIZED);
    }
    let right = outside("/api/login", "1.2.3.4, 203.0.113.7", password.clone());
    let (status, text) = send(&app, right).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert!(text.contains("15 Min"), "{text}");
    // Eine neue Adresse wartet jetzt auch, die bekannte und das Gerät selbst nicht.
    let other = outside("/api/login", "198.51.100.10", password.clone());
    assert_eq!(send(&app, other).await.0, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(send(&app, known()).await.0, StatusCode::NO_CONTENT);
    let local = request(Method::POST, "/api/login", Some(password));
    assert_eq!(send(&app, local).await.0, StatusCode::NO_CONTENT);
}

/// Wie `call`, aber von dem Gerät mit diesem Cookie.
async fn ask(
    app: &Router,
    cookie: &str,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut req = request(method, uri, body);
    req.headers_mut()
        .insert(header::COOKIE, cookie.parse().unwrap());
    let (status, text) = send(app, req).await;
    (status, serde_json::from_str(&text).unwrap_or_default())
}

/// Ein Dashboard mit einem Admin und den eingeladenen Konten `Anna` und `Bert`.
struct Team {
    app: Router,
    admin: String,
    anna: String,
    bert: String,
}

async fn team(anna_bots: u32) -> Team {
    let manager = Manager::with_retry(Arc::new(Fake::default()), Duration::from_millis(20));
    let app = router(manager, None);
    let setup = request(Method::POST, "/api/setup", Some(login()));
    let admin = cookie(app.clone().oneshot(setup).await.unwrap()).0;
    let mut joined = vec![];
    for (name, bots) in [("Anna", anna_bots), ("Bert", 0)] {
        let body = json!({"admin": false, "bots": bots});
        let (status, v) = ask(&app, &admin, Method::POST, "/api/invites", Some(body)).await;
        assert_eq!((status, &v["local"]), (StatusCode::OK, &json!(true)));
        let link = v["link"].as_str().unwrap();
        let token = link.strip_prefix("http://127.0.0.1:9090/#invite=").unwrap();
        let body = json!({"token": token, "name": name, "password": PASSWORD});
        let req = request(Method::POST, "/api/join", Some(body.clone()));
        joined.push(cookie(app.clone().oneshot(req).await.unwrap()).0);
        let again = request(Method::POST, "/api/join", Some(body));
        assert_eq!(send(&app, again).await.0, StatusCode::BAD_REQUEST);
    }
    let bert = joined.pop().unwrap();
    let anna = joined.pop().unwrap();
    Team {
        app,
        admin,
        anna,
        bert,
    }
}

#[tokio::test]
async fn everyone_sees_only_their_own_bots() {
    let t = team(1).await;
    let new = |name: &str| Some(json!({ "name": name }));
    let make = |who, name| ask(&t.app, who, Method::POST, "/api/bots", new(name));
    let (status, v) = make(&t.admin, "Nova").await;
    assert_eq!(
        (status, &v["level"]),
        (StatusCode::CREATED, &json!("owner"))
    );
    let (status, v) = make(&t.anna, "Luna").await;
    assert_eq!(status, StatusCode::CREATED);
    let luna = v["id"].as_str().unwrap().to_owned();
    let (_, directory) = ask(&t.app, &t.admin, Method::GET, "/api/users", None).await;
    let anna = directory["users"]
        .as_array()
        .unwrap()
        .iter()
        .find(|user| user["name"] == "Anna")
        .unwrap();
    let id = anna["id"].as_str().unwrap();
    assert_eq!(directory["shares"][id][&luna], "owner");
    // Einer ist erlaubt, Bert darf keinen anlegen. Nichts davon bleibt zurück.
    let (status, v) = make(&t.anna, "Zuviel").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(v["error"].as_str().unwrap().contains("nur einen"));
    assert_eq!(make(&t.bert, "Zuviel").await.0, StatusCode::BAD_REQUEST);

    let names = |who| {
        let app = t.app.clone();
        async move {
            let (_, v) = ask(&app, who, Method::GET, "/api/bots", None).await;
            let all = v.as_array().unwrap().iter();
            all.map(|b| b["name"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        }
    };
    assert_eq!(names(&t.admin).await, ["Nova", "Luna"]);
    assert_eq!(names(&t.anna).await, ["Luna"]);
    assert!(names(&t.bert).await.is_empty());

    // Nach dem Löschen ist wieder Platz.
    let gone = ask(
        &t.app,
        &t.anna,
        Method::DELETE,
        &format!("/api/bots/{luna}"),
        None,
    )
    .await;
    assert_eq!(gone.0, StatusCode::NO_CONTENT);
    assert_eq!(make(&t.anna, "Luna 2").await.0, StatusCode::CREATED);
}

/// Jede Route eines Bots und die Stufe, die sie mindestens verlangt.
fn bot_routes() -> Vec<(Method, &'static str, usize)> {
    let server = [
        (Method::GET, "/servers/5/settings", 1),
        (Method::PUT, "/servers/5/settings/levels", 2),
        (Method::GET, "/servers/5/filters", 1),
        (Method::GET, "/servers/5/music", 1),
        // Lesen darf personenbezogene Daten nur, wer sie auch löschen darf.
        (Method::GET, "/servers/5/members/7", 2),
        (Method::DELETE, "/servers/5/members/7", 2),
        (Method::POST, "/servers/5/music", 2),
        (Method::GET, "/servers/5/actions", 2),
        (Method::POST, "/servers/5/actions/kick", 2),
        (Method::POST, "/servers/5/actions/x", 2),
        (Method::POST, "/servers/5/feeds", 2),
        (Method::DELETE, "/servers/5/feeds/1", 2),
        (Method::GET, "/servers/5/sounds", 1),
        (Method::PUT, "/servers/5/sounds/x", 2),
        (Method::DELETE, "/servers/5/sounds/x", 2),
        (Method::GET, "/servers/5/queue", 3),
        (Method::POST, "/servers/5/queue", 3),
        (Method::DELETE, "/servers/5/queue/x", 3),
        (Method::GET, "/servers/5/profile", 1),
        (Method::PUT, "/servers/5/profile", 2),
    ];
    let bot = [
        (Method::GET, "/configs", 2),
        (Method::GET, "/music/cookies", 3),
        (Method::POST, "/music/cookies", 3),
        (Method::PUT, "/music/cookies", 3),
        (Method::DELETE, "/music/cookies", 3),
        (Method::POST, "/music/cookies/test", 3),
        (Method::GET, "/servers/42/music/cookies", 3),
        (Method::POST, "/servers/42/music/cookies", 3),
        (Method::PUT, "/servers/42/music/cookies", 3),
        (Method::DELETE, "/servers/42/music/cookies", 3),
        (Method::POST, "/servers/42/music/cookies/test", 3),
        (Method::GET, "/metrics/1h", 1),
        (Method::GET, "/profile", 1),
        (Method::PUT, "/profile", 2),
        // Im Protokoll stehen Fehlertexte aus Discord, das ist nichts zum Mitlesen.
        (Method::GET, "/log", 2),
        (Method::PUT, "/log", 2),
        (Method::DELETE, "/log", 2),
        (Method::POST, "/check", 2),
        (Method::PUT, "/presence", 2),
        (Method::PUT, "", 2),
        (Method::POST, "/start", 2),
        (Method::POST, "/stop", 2),
        (Method::PUT, "/token", 3),
        (Method::PUT, "/ai-key", 3),
        (Method::GET, "/guests", 3),
        (Method::PUT, "/guests", 3),
        (Method::GET, "/rights", 3),
        (Method::PUT, "/rights", 3),
        (Method::DELETE, "", 3),
        (Method::GET, "/uptime", 1),
        (Method::POST, "/uptime/incidents", 2),
        (Method::POST, "/uptime/incidents/9/end", 2),
        (Method::DELETE, "/uptime/incidents/9", 2),
        (Method::PUT, "/uptime/public", 3),
        (Method::PUT, "/uptime/webhook", 3),
    ];
    server.into_iter().chain(bot).collect()
}

#[tokio::test]
async fn every_bot_route_checks_the_level() {
    let t = team(1).await;
    let new = Some(json!({"name": "Luna"}));
    let (_, v) = ask(&t.app, &t.anna, Method::POST, "/api/bots", new).await;
    let bot = format!("/api/bots/{}", v["id"].as_str().unwrap());
    // Dieselbe ID in anderer Schreibweise darf nichts ändern.
    let odd = bot.replacen('-', "%2D", 1);
    let share = |who, name: &str, level: Value| {
        let body = json!({"name": name, "level": level});
        let path = format!("{bot}/rights");
        let app = t.app.clone();
        async move { ask(&app, who, Method::PUT, &path, Some(body)).await }
    };
    for (level, given) in [None, Some("view"), Some("edit"), Some("owner")]
        .into_iter()
        .enumerate()
    {
        if let Some(given) = given {
            let by = if given == "owner" { &t.admin } else { &t.anna };
            let (status, v) = share(by, "bert", json!(given)).await;
            assert_eq!(status, StatusCode::OK);
            let expected = json!({"name": "Bert", "level": given});
            assert!(v.as_array().unwrap().contains(&expected), "{v}");
        }
        for (method, end, needed) in bot_routes() {
            // Der leere Inhalt scheitert, aber erst nach der Prüfung des Rechts.
            for bot in [&bot, &odd] {
                if level == 3 && end.is_empty() && method == Method::DELETE {
                    continue;
                }
                let uri = format!("{bot}{end}");
                let body = Some(json!([]));
                let (status, _) = ask(&t.app, &t.bert, method.clone(), &uri, body).await;
                let refused = status == StatusCode::FORBIDDEN;
                assert_eq!(
                    refused,
                    level > 0 && level < needed,
                    "{given:?} {method} {uri}"
                );
                assert_ne!(status, StatusCode::UNAUTHORIZED);
                if level == 0 {
                    assert_eq!(status, StatusCode::NOT_FOUND, "{method} {uri}");
                }
            }
        }
    }
    // Besitz vergibt und nimmt nur ein Admin.
    for (name, level) in [
        ("Bert", json!(null)),
        ("Anna", json!("edit")),
        ("Bert", json!("owner")),
    ] {
        assert_eq!(share(&t.anna, name, level).await.0, StatusCode::BAD_REQUEST);
    }
    let bad = share(&t.anna, "Bert", json!("admin")).await;
    assert!(bad.0.is_client_error());
    assert_eq!(share(&t.admin, "Bert", json!(null)).await.0, StatusCode::OK);
    let (status, _) = ask(&t.app, &t.bert, Method::POST, &format!("{bot}/stop"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn problems_are_listed_only_for_bots_one_may_manage() {
    let t = team(1).await;
    let new = Some(json!({"name": "fatal", "token": token(1)}));
    let (_, v) = ask(&t.app, &t.anna, Method::POST, "/api/bots", new).await;
    let bot = format!("/api/bots/{}", v["id"].as_str().unwrap());
    ask(&t.app, &t.anna, Method::POST, &format!("{bot}/start"), None).await;
    let count = |who: String| {
        let app = t.app.clone();
        async move {
            let (status, v) = ask(&app, &who, Method::GET, "/api/trouble", None).await;
            assert_eq!(status, StatusCode::OK);
            let found = v.as_array().unwrap().len();
            // Wer nichts davon sehen darf, sieht auch sonst nichts von diesem Bot.
            let (status, v) = ask(&app, &who, Method::GET, "/api/activity", None).await;
            assert_eq!(status, StatusCode::OK);
            assert!(found > 0 || v.as_array().unwrap().iter().all(|e| e["level"] == "info"));
            found
        }
    };
    for _ in 0..200 {
        if count(t.anna.clone()).await > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(count(t.anna.clone()).await > 0 && count(t.admin.clone()).await > 0);
    assert_eq!(count(t.bert.clone()).await, 0);
    for (level, visible) in [("view", false), ("edit", true)] {
        let body = Some(json!({"name": "Bert", "level": level}));
        ask(&t.app, &t.anna, Method::PUT, &format!("{bot}/rights"), body).await;
        assert_eq!(count(t.bert.clone()).await > 0, visible, "{level}");
    }
}

#[tokio::test]
async fn only_admins_manage_accounts() {
    let t = team(0).await;
    let rights = json!({"admin": true, "bots": 0});
    let (_, v) = ask(&t.app, &t.admin, Method::GET, "/api/users", None).await;
    let id = |name: &str| {
        let all = v["users"].as_array().unwrap();
        let user = all.iter().find(|u| u["name"] == name).unwrap();
        user["id"].as_str().unwrap().to_owned()
    };
    let (chief, anna, bert) = (id("Chef"), id("Anna"), id("Bert"));
    let (_, mine) = ask(&t.app, &t.anna, Method::GET, "/api/session", None).await;
    let (_, other) = ask(&t.app, &t.bert, Method::GET, "/api/session", None).await;
    assert!(mine["profile"].is_string());
    assert_ne!(mine["profile"], other["profile"]);
    assert_ne!(mine["profile"], anna);
    assert_eq!(v["me"], json!(chief));
    let text = v.to_string();
    assert!(!text.contains("argon2") && !text.contains("hash"), "{text}");

    let anna_path = format!("/api/users/{anna}");
    for (method, uri, body) in [
        (Method::GET, "/api/users".to_owned(), None),
        (Method::GET, "/api/history".into(), None),
        (Method::GET, "/api/log".into(), None),
        (Method::GET, "/api/music/sources".into(), None),
        (Method::PUT, "/api/music/sources".into(), Some(json!([]))),
        (Method::GET, "/api/music/cookies".into(), None),
        (Method::PUT, "/api/music/cookies".into(), Some(json!("x"))),
        (Method::DELETE, "/api/music/cookies".into(), None),
        (Method::POST, "/api/music/cookies/test".into(), None),
        (Method::POST, "/api/invites".into(), Some(rights.clone())),
        (Method::DELETE, "/api/invites/x".into(), None),
        (Method::PUT, anna_path.clone(), Some(rights.clone())),
        (Method::DELETE, anna_path.clone(), None),
        (Method::POST, format!("{anna_path}/password"), None),
        (Method::DELETE, format!("{anna_path}/second"), None),
        (
            Method::PUT,
            "/api/limits".into(),
            Some(
                json!({"second": true, "idle": 12, "inactive": 90, "leaked": true, "length": 12, "load": false}),
            ),
        ),
        (Method::GET, "/api/groups".into(), None),
        (Method::POST, "/api/groups".into(), Some(json!({}))),
        (Method::PUT, "/api/groups/x".into(), Some(json!({}))),
        (Method::DELETE, "/api/groups/x".into(), None),
        (Method::GET, "/api/system".into(), None),
        (Method::GET, "/api/feeds".into(), None),
        (Method::POST, "/api/feeds".into(), Some(json!({}))),
        (Method::PUT, "/api/feeds/x".into(), Some(json!({}))),
        (Method::DELETE, "/api/feeds/x".into(), None),
        (Method::POST, "/api/feeds/x/posts".into(), Some(json!({}))),
        (Method::PUT, "/api/feeds/x/posts/y".into(), Some(json!({}))),
        (Method::DELETE, "/api/feeds/x/posts/y".into(), None),
        (Method::GET, "/api/mailer".into(), None),
        (Method::PUT, "/api/mailer".into(), Some(json!({}))),
        (Method::DELETE, "/api/mailer".into(), None),
        (Method::GET, "/api/watchers".into(), None),
        (Method::POST, "/api/watchers".into(), Some(json!({}))),
        (Method::DELETE, "/api/watchers/x".into(), None),
        (Method::GET, "/api/legal".into(), None),
        (Method::PUT, "/api/legal".into(), Some(json!({}))),
        (Method::POST, "/api/legal/draft".into(), Some(json!({}))),
        (Method::GET, "/api/safety".into(), None),
        (Method::POST, "/api/safety".into(), None),
        (
            Method::PUT,
            "/api/safety".into(),
            Some(json!({"on": false})),
        ),
        (Method::GET, "/api/door".into(), None),
        (Method::PUT, "/api/door".into(), Some(json!({}))),
        (Method::DELETE, "/api/door".into(), None),
        (Method::GET, "/api/offsite".into(), None),
        (Method::PUT, "/api/offsite".into(), Some(json!({}))),
        (Method::DELETE, "/api/offsite".into(), None),
        (Method::POST, "/api/offsite/run".into(), None),
    ] {
        let (status, _) = ask(&t.app, &t.anna, method.clone(), &uri, body).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {uri}");
    }
    let (status, v) = ask(&t.app, &t.anna, Method::GET, "/api/session", None).await;
    let expected = json!({"signed_in": true, "name": "Anna", "admin": false, "bots": 0, "must": false,
            "profile": mine["profile"],
            "users": false, "history": false, "passkeys": false, "short": false, "length": 12,
            "load": false, "newer": null, "tastes": {}, "version": env!("CARGO_PKG_VERSION"),
            "legal": {"imprint": false, "privacy": false}});
    assert_eq!((status, v), (StatusCode::OK, expected));

    // Sich selbst sperrt niemand aus Versehen aus.
    let me = format!("/api/users/{chief}");
    let own = [
        (Method::DELETE, me.clone(), None),
        (Method::POST, format!("{me}/password"), None),
        (Method::PUT, me, Some(json!({"admin": false, "bots": 1}))),
    ];
    for (method, uri, body) in own {
        let (status, _) = ask(&t.app, &t.admin, method.clone(), &uri, body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{method} {uri}");
    }

    let path = format!("{anna_path}/password");
    let (_, v) = ask(&t.app, &t.admin, Method::POST, &path, None).await;
    let link = v["link"].as_str().unwrap();
    let token = link.split_once("#reset=").unwrap().1;
    let bots = |who| ask(&t.app, who, Method::GET, "/api/bots", None);
    assert_eq!(bots(&t.anna).await.0, StatusCode::UNAUTHORIZED);
    let body = json!({"token": token, "password": "ein neues Passwort"});
    let req = request(Method::POST, "/api/join", Some(body));
    let anna = cookie(t.app.clone().oneshot(req).await.unwrap()).0;
    let name = Some(json!({"name": "Anna K."}));
    let (status, _) = ask(&t.app, &anna, Method::PUT, "/api/name", name).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, _) = ask(&t.app, &t.admin, Method::PUT, &anna_path, Some(rights)).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let path = format!("/api/users/{bert}");
    assert_eq!(
        ask(&t.app, &anna, Method::DELETE, &path, None).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(bots(&t.bert).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(
        ask(&t.app, &anna, Method::DELETE, &path, None).await.0,
        StatusCode::NOT_FOUND
    );

    let (_, v) = ask(&t.app, &anna, Method::GET, "/api/history", None).await;
    let last = &v[0];
    assert_eq!(last["who"], "Anna K.");
    assert_eq!(last["what"], "Konto Bert gelöscht");
    assert!(!v.to_string().contains(token), "{v}");
}

#[tokio::test]
async fn everyone_can_take_their_data_along_and_leave() {
    let t = team(0).await;
    let (status, v) = ask(&t.app, &t.anna, Method::GET, "/api/me", None).await;
    assert_eq!(
        (status, &v["konto"]["name"]),
        (StatusCode::OK, &json!("Anna"))
    );
    let text = v.to_string();
    assert!(!text.contains("argon2") && !text.contains("Bert") && !text.contains("Chef"));
    // Der letzte Admin sperrte sonst alle aus.
    let (status, _) = ask(&t.app, &t.admin, Method::DELETE, "/api/me", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = ask(&t.app, &t.anna, Method::DELETE, "/api/me", None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = ask(&t.app, &t.anna, Method::GET, "/api/me", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (_, v) = ask(&t.app, &t.admin, Method::GET, "/api/history", None).await;
    assert_eq!(v[0]["what"], "Eigenes Konto gelöscht");
}

#[tokio::test]
async fn a_longer_minimum_applies_at_the_next_sign_in() {
    let t = team(0).await;
    let rules = |length: usize, load: bool| {
        let new = json!({"second": false, "idle": 12, "inactive": 90, "leaked": false,
            "length": length, "load": load});
        ask(&t.app, &t.admin, Method::PUT, "/api/limits", Some(new))
    };
    for length in [0, 11, 65] {
        assert_eq!(rules(length, false).await.0, StatusCode::BAD_REQUEST);
    }
    assert_eq!(rules(30, true).await.0, StatusCode::NO_CONTENT);
    // Die Auslastung dürfen jetzt alle sehen, gemessen wird im Test nicht.
    let (status, _) = ask(&t.app, &t.anna, Method::GET, "/api/system", None).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);

    let enter = |password: &str| {
        let body = json!({"name": "Anna", "password": password});
        from(&t.app, "", Method::POST, "/api/login", Some(body))
    };
    let (status, anna) = enter(PASSWORD).await;
    let anna = anna.unwrap();
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, v) = ask(&t.app, &anna, Method::GET, "/api/session", None).await;
    assert_eq!((&v["short"], &v["length"]), (&json!(true), &json!(30)));
    let (status, _) = ask(&t.app, &anna, Method::GET, "/api/bots", None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let long = "ein wirklich sehr langes neues Passwort";
    let new = |new: &str| Some(json!({"old": PASSWORD, "new": new}));
    let short = new("ein anderes Passwort");
    let (status, v) = ask(&t.app, &anna, Method::PUT, "/api/password", short).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(v["error"].as_str().unwrap().contains("30 bis"), "{v}");
    let (_, anna) = from(&t.app, &anna, Method::PUT, "/api/password", new(long)).await;
    let (status, _) = ask(&t.app, &anna.unwrap(), Method::GET, "/api/bots", None).await;
    assert_eq!(status, StatusCode::OK);

    // Lockert ein Admin die Regel, muss niemand mehr etwas ändern.
    let body = json!({"name": "Bert", "password": PASSWORD});
    let (_, bert) = from(&t.app, "", Method::POST, "/api/login", Some(body)).await;
    let bert = bert.unwrap();
    let (status, _) = ask(&t.app, &bert, Method::GET, "/api/bots", None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(rules(12, false).await.0, StatusCode::NO_CONTENT);
    let (status, _) = ask(&t.app, &bert, Method::GET, "/api/bots", None).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn tastes_stay_with_their_account_and_devices_show_their_address() {
    let t = team(0).await;
    let look = json!({"strength": 0, "length": 30, "start": "board"});
    let path = "/api/tastes/look";
    let (status, v) = ask(&t.app, &t.anna, Method::PUT, path, Some(look.clone())).await;
    assert_eq!((status, &v), (StatusCode::OK, &look));
    let (_, v) = ask(&t.app, &t.anna, Method::GET, "/api/session", None).await;
    assert_eq!(v["tastes"]["look"], look);
    let (_, v) = ask(&t.app, &t.bert, Method::GET, "/api/tastes", None).await;
    assert_eq!(v, json!({}));
    let path = "/api/tastes/boards";
    let bad = json!([{"name": "x", "items": [{"title": "", "w": 1, "h": 1,
        "thing": {"kind": "frame", "url": "javascript:alert(1)"}}]}]);
    let (status, _) = ask(&t.app, &t.anna, Method::PUT, path, Some(bad)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (_, v) = ask(&t.app, &t.anna, Method::GET, "/api/seats", None).await;
    assert_eq!(v[0]["latest"], "127.0.0.1");
}

#[tokio::test]
async fn addresses_from_outside_are_exact_for_the_owner_only() {
    let manager = Manager::new(Arc::new(Fake::default()));
    let app = router(manager, Some("https://bots.example.org"));
    let setup = request(Method::POST, "/api/setup", Some(login()));
    cookie(app.clone().oneshot(setup).await.unwrap());
    let outside = |method, path: &str, cookie: &str, ip: &str, body| {
        let mut req = request(method, path, body);
        let h = req.headers_mut();
        h.insert(header::HOST, "bots.example.org".parse().unwrap());
        h.insert(header::ORIGIN, "https://bots.example.org".parse().unwrap());
        h.insert(header::COOKIE, cookie.parse().unwrap());
        let chain = format!("6.6.6.6, {ip}");
        h.insert("x-forwarded-for", chain.parse().unwrap());
        req
    };
    let enter = outside(
        Method::POST,
        "/api/login",
        "",
        "2001:db8::17",
        Some(login()),
    );
    let own = cookie(app.clone().oneshot(enter).await.unwrap()).0;
    // Ohne zweiten Faktor ist hier Schluss, die neue Adresse zählt trotzdem nicht mit.
    let seats = outside(Method::GET, "/api/seats", &own, "198.51.100.9", None);
    assert_eq!(send(&app, seats).await.0, StatusCode::FORBIDDEN);
    let me = outside(Method::GET, "/api/me", &own, "198.51.100.9", None);
    let (status, text) = send(&app, me).await;
    assert_eq!(status, StatusCode::OK);
    let v: Value = serde_json::from_str(&text).unwrap();
    let seat = v["angemeldete_geraete"].as_array().unwrap();
    let seat = seat
        .iter()
        .find(|s| s["adresse_beim_anmelden"] == "2001:db8::17");
    assert_eq!(seat.unwrap()["letzte_adresse"], "198.51.100.9");
    // Der Verlauf, den auch andere sehen, kennt nur das Netz.
    assert!(!v["verlauf"].to_string().contains("2001:db8::17"));
}

#[tokio::test]
async fn own_feeds_are_public_and_everything_else_stays_inside() {
    let manager = Manager::new(Arc::new(Fake::default()));
    let monitor = Monitor::in_memory(manager.clone(), uptime::discord());
    let access = web::Access::new(Auth::in_memory(), None).unwrap();
    let app = web::router(manager, access.clone(), monitor.clone());
    let page = web::status_page(monitor.clone(), access);
    let req = request(Method::POST, "/api/setup", Some(login()));
    let admin = cookie(app.clone().oneshot(req).await.unwrap()).0;
    let run = |method, path: String, body| {
        let (app, admin) = (app.clone(), admin.clone());
        async move { ask(&app, &admin, method, &path, body).await }
    };
    let feed = |slug: &str, shown: bool| {
        Some(
            json!({"slug": slug, "title": "Neues & mehr", "about": "", "link": "",
            "shown": shown, "incidents": true}),
        )
    };
    let (status, v) = run(Method::POST, "/api/feeds".into(), feed("neues", true)).await;
    assert_eq!(status, StatusCode::OK, "{v}");
    assert_eq!(v["start"], "http://127.0.0.1:9091/feed/");
    let id = v["feeds"][0]["id"].as_str().unwrap().to_owned();
    let again = run(Method::POST, "/api/feeds".into(), feed("neues", true)).await;
    assert_eq!(again.0, StatusCode::BAD_REQUEST);
    run(Method::POST, "/api/feeds".into(), feed("still", false)).await;
    let post = |title: &str| Some(json!({"title": title, "text": "<b>x</b>", "link": ""}));
    let path = format!("/api/feeds/{id}/posts");
    let (status, v) = run(Method::POST, path.clone(), post("Erster")).await;
    assert_eq!(status, StatusCode::OK);
    let (own, bad) = (v["feeds"][0]["posts"][0]["id"].as_str().unwrap(), post(""));
    assert_eq!(
        run(Method::POST, path.clone(), bad).await.0,
        StatusCode::BAD_REQUEST
    );
    let foreign = run(Method::POST, "/api/feeds/x/posts".into(), post("y")).await;
    assert_eq!(foreign.0, StatusCode::NOT_FOUND);
    run(Method::PUT, format!("{path}/{own}"), post("Geändert")).await;

    let req = Request::get("/feed/neues.xml").body(Body::empty()).unwrap();
    let res = page.clone().oneshot(req).await.unwrap();
    let kind = res.headers()[header::CONTENT_TYPE].to_str().unwrap();
    assert!(kind.starts_with("application/rss+xml"));
    let csp = res.headers()[header::CONTENT_SECURITY_POLICY]
        .to_str()
        .unwrap();
    assert!(csp.ends_with("frame-ancestors http://127.0.0.1:9090 http://localhost:9090"));
    let (status, text) = visit(&page, Method::GET, "/feed/neues.xml").await;
    assert_eq!(status, StatusCode::OK);
    assert!(text.contains("Neues &amp; mehr") && text.contains("Geändert"));
    assert!(!text.contains("<b>"));
    // Wer die Adresse kennt, kommt auch an den anderen, aber die Seite nennt ihn nicht.
    let (status, _) = visit(&page, Method::GET, "/feed/still.xml").await;
    assert_eq!(status, StatusCode::OK);
    let (_, text) = visit(&page, Method::GET, "/status.json").await;
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(
        v["feeds"],
        json!([{"title": "Neues & mehr", "path": "/feed/neues.xml"}])
    );
    let (_, v) = run(Method::GET, "/api/outside".into(), None).await;
    assert_eq!(v["feeds"].as_array().unwrap().len(), 1);
    let (_, v) = run(Method::GET, format!("/api/outside/feeds/{id}"), None).await;
    assert_eq!(v["posts"][0]["title"], "Geändert");
    for path in ["/feed/x.xml", "/feed/neues", "/feed/..%2fneues.xml"] {
        let (status, _) = visit(&page, Method::GET, path).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
    }
    run(Method::DELETE, format!("/api/feeds/{id}"), None).await;
    let (status, _) = visit(&page, Method::GET, "/feed/neues.xml").await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Mit eigener Domain darf nur sie die Statusseite einbetten.
    let access = web::Access::new(Auth::in_memory(), Some("https://bots.example.org")).unwrap();
    let page = web::status_page(monitor, access);
    let req = Request::get("/").body(Body::empty()).unwrap();
    let res = page.oneshot(req).await.unwrap();
    let csp = res.headers()[header::CONTENT_SECURITY_POLICY]
        .to_str()
        .unwrap();
    assert!(csp.contains("frame-ancestors https://bots.example.org http://127"));
}

#[tokio::test]
async fn errors_are_pages_for_people_and_json_for_programs() {
    let manager = Manager::new(Arc::new(Fake::default()));
    let monitor = Monitor::in_memory(manager.clone(), uptime::discord());
    let access = web::Access::new(Auth::in_memory(), None).unwrap();
    let app = web::router(manager, access.clone(), monitor.clone());
    let page = web::status_page(monitor, access);
    let ask = |app: &Router, method, path: &str, accept: &'static str| {
        let mut req = request(method, path, None);
        let accept = header::HeaderValue::from_static(accept);
        req.headers_mut().insert(header::ACCEPT, accept);
        app.clone().oneshot(req)
    };
    let browser = "text/html,application/xhtml+xml,*/*;q=0.8";
    for (app, path) in [
        (&app, "/gibt/es/nicht"),
        (&app, "/.env"),
        (&app, "/<script>alert(1)</script>"),
        (&page, "/kein-bot"),
        (&page, "/feed/x.xml"),
        (&page, "/a/b/c"),
    ] {
        let path = path.replace('<', "%3C").replace('>', "%3E");
        let res = ask(app, Method::GET, &path, browser).await.unwrap();
        assert_eq!(res.status(), StatusCode::NOT_FOUND, "{path}");
        let h = res.headers().clone();
        assert_eq!(h[header::CONTENT_TYPE], "text/html; charset=utf-8");
        assert_eq!(h[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        let csp = h[header::CONTENT_SECURITY_POLICY].to_str().unwrap();
        assert!(
            csp.starts_with("default-src 'none'; style-src 'sha256-"),
            "{csp}"
        );
        assert!(!csp.contains("unsafe"));
        let text = to_bytes(res.into_body(), 1 << 20).await.unwrap();
        let text = String::from_utf8(text.to_vec()).unwrap();
        assert!(text.contains(">404<") && !text.contains("{{"), "{text}");
        assert!(!text.contains("alert(1)") && !text.contains("<script"));

        let res = ask(app, Method::GET, &path, "*/*").await.unwrap();
        assert_eq!(res.status(), StatusCode::NOT_FOUND);
        assert_ne!(
            res.headers().get(header::CONTENT_TYPE),
            h.get(header::CONTENT_TYPE)
        );
    }
    // Die Schnittstelle bleibt bei JSON und verraet nicht, was es gibt.
    for path in ["/api/bots", "/api/gibt-es-nicht"] {
        let res = ask(&app, Method::GET, path, browser).await.unwrap();
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED, "{path}");
        assert_eq!(res.headers()[header::CONTENT_TYPE], "application/json");
    }
}

#[tokio::test]
async fn legal_texts_are_public_on_both_pages() {
    let manager = Manager::new(Arc::new(Fake::default()));
    let monitor = Monitor::in_memory(manager.clone(), uptime::discord());
    let access = web::Access::new(Auth::in_memory(), None).unwrap();
    let app = web::router(manager, access.clone(), monitor.clone());
    let page = web::status_page(monitor, access);
    let req = request(Method::POST, "/api/setup", Some(login()));
    let admin = cookie(app.clone().oneshot(req).await.unwrap()).0;
    let (_, text) = visit(&page, Method::GET, "/").await;
    assert!(!text.contains("/impressum") && !text.contains("<!-- links"));

    let new = json!({"imprint": "# Wer\n\n<b>Erika</b>", "privacy": ""});
    let (status, _) = ask(&app, &admin, Method::PUT, "/api/legal", Some(new)).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, text) = send(&app, request(Method::GET, "/impressum", None)).await;
    assert!(text.contains("<h2>Wer</h2><p>&lt;b&gt;Erika&lt;/b&gt;</p>"));
    let (status, own) = visit(&page, Method::GET, "/impressum").await;
    assert_eq!((status, &own), (StatusCode::OK, &text));
    // Gestaltung und Bilder gibt es ohne Anmeldung auf beiden Seiten.
    let files = text.split("href=\"").chain(text.split("src=\""));
    let files: Vec<_> = files.filter_map(|s| s.split('"').next()).collect();
    let files: Vec<_> = files.into_iter().filter(|f| f.starts_with('/')).collect();
    assert!(files.contains(&"/status.css") && files.contains(&"/theme.js"));
    for file in files {
        for page in [&app, &page] {
            assert_eq!(visit_raw(page, file).await, StatusCode::OK, "{file}");
        }
    }
    let (_, text) = visit(&page, Method::GET, "/").await;
    assert!(text.contains("href=\"/impressum\"") && !text.contains("href=\"/datenschutz\""));
    let (_, v) = call(&app, Method::GET, "/api/session", None).await;
    assert_eq!(v["legal"], json!({"imprint": true, "privacy": false}));

    let operator = json!({"name": "Erika", "address": "Weg 1", "mail": "a@example.org"});
    let path = "/api/legal/draft";
    let (status, v) = ask(&app, &admin, Method::POST, path, Some(operator)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(v["privacy"].as_str().unwrap().contains("Erika"));
    let (_, v) = ask(&app, &admin, Method::GET, "/api/legal", None).await;
    assert_eq!(
        v["privacy"], "",
        "ein Entwurf wird nicht von selbst gespeichert"
    );
    // Ohne Datei gibt es nichts zu sichern.
    let (status, _) = ask(&app, &admin, Method::GET, "/api/offsite", None).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn member_data_can_be_read_and_deleted_per_server() {
    let (app, fake, _) = app().await;
    let id = create(&app, "a", 1).await;
    let path = |server: &str, user: &str| format!("/api/bots/{id}/servers/{server}/members/{user}");
    call(&app, Method::POST, &format!("/api/bots/{id}/start"), None).await;
    wait_for(&app, "online").await;
    let s = fake.session.lock().unwrap().clone().unwrap();
    s.identify(1);
    s.update(|l| l.guild_available(5, "Fünf".into()));
    let (status, v) = call(&app, Method::GET, &path("5", "7"), None).await;
    assert_eq!((status, v), (StatusCode::OK, json!({"about": []})));
    let (status, _) = call(&app, Method::DELETE, &path("5", "7"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    for (server, user, wanted) in [
        ("6", "7", StatusCode::NOT_FOUND),
        ("5", "0", StatusCode::BAD_REQUEST),
        ("5", "18446744073709551615", StatusCode::BAD_REQUEST),
        ("5", "x", StatusCode::BAD_REQUEST),
    ] {
        for method in [Method::GET, Method::DELETE] {
            let (status, _) = call(&app, method, &path(server, user), None).await;
            assert_eq!(status, wanted, "{server} {user}");
        }
    }
    let (_, v) = call(&app, Method::GET, "/api/history", None).await;
    assert_eq!(v[0]["what"], "Daten eines Mitglieds gelöscht");
}

/// Rechnet wie die App auf dem Handy.
fn app_code(setup: &Value, ahead: u64) -> String {
    use hmac::{Hmac, Mac};
    let secret = setup["secret"].as_str().unwrap().replace(' ', "");
    let mut bits = String::new();
    for letter in secret.bytes() {
        let value = if letter < b'A' {
            letter - b'2' + 26
        } else {
            letter - b'A'
        };
        bits += &format!("{value:05b}");
    }
    let bytes = (0..20).map(|i| u8::from_str_radix(&bits[i * 8..i * 8 + 8], 2).unwrap());
    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs() / 30 + ahead;
    let mut mac = Hmac::<sha1::Sha1>::new_from_slice(&bytes.collect::<Vec<_>>()).unwrap();
    mac.update(&now.to_be_bytes());
    let hash = mac.finalize().into_bytes();
    let start = (hash[19] & 15) as usize;
    let part: [u8; 4] = hash[start..start + 4].try_into().unwrap();
    format!("{:06}", (u32::from_be_bytes(part) << 1 >> 1) % 1_000_000)
}

#[tokio::test]
async fn second_factor_protects_the_sign_in() {
    let t = team(1).await;
    let (get, post, put) = (Method::GET, Method::POST, Method::PUT);
    let enter = |body: Value| send(&t.app, request(Method::POST, "/api/login", Some(body)));
    let with = |code: &str| json!({"name": "anna", "password": PASSWORD, "code": code});

    let wrong = Some(json!({"password": "falsch geraten"}));
    let (status, _) = ask(&t.app, &t.anna, post.clone(), "/api/second", wrong).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let own = Some(json!({"password": PASSWORD}));
    let (status, setup) = ask(&t.app, &t.anna, post.clone(), "/api/second", own.clone()).await;
    assert_eq!(status, StatusCode::OK);
    let uri = setup["uri"].as_str().unwrap();
    assert!(uri.starts_with("otpauth://totp/Discord%20BMI:Anna?secret="));
    assert!(setup["qr"].as_str().unwrap().starts_with("M0 0h7v1h-7z"));
    // Noch nicht bestätigt: Das Passwort allein reicht weiter.
    assert_eq!(enter(login()).await.0, StatusCode::NO_CONTENT);
    let plain = json!({"name": "anna", "password": PASSWORD});
    assert_eq!(enter(plain.clone()).await.0, StatusCode::NO_CONTENT);

    let bad = Some(json!({"code": "12345"}));
    let (status, _) = ask(&t.app, &t.anna, put.clone(), "/api/second", bad).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    // Nur einmal berechnen: Nach 30 Sekunden kaeme sonst schon der naechste, gueltige Code.
    let used = app_code(&setup, 0);
    let mut req = request(put.clone(), "/api/second", Some(json!({"code": used})));
    req.headers_mut()
        .insert(header::COOKIE, t.anna.parse().unwrap());
    let res = t.app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let anna = res.headers()[header::SET_COOKIE].to_str().unwrap();
    let anna = anna.split(';').next().unwrap().to_owned();
    let body = to_bytes(res.into_body(), 1 << 20).await.unwrap();
    let spares: Value = serde_json::from_slice(&body).unwrap();
    let spares = spares["spares"].as_array().unwrap().clone();
    assert_eq!(spares.len(), 10);
    let bots = |who: String| {
        let app = t.app.clone();
        async move { ask(&app, &who, Method::GET, "/api/bots", None).await.0 }
    };
    assert_eq!(bots(t.anna.clone()).await, StatusCode::UNAUTHORIZED);
    assert_eq!(bots(anna.clone()).await, StatusCode::OK);

    // Ohne Code gibt es keine Sitzung, ein Code gilt nur einmal.
    let res = t
        .app
        .clone()
        .oneshot(request(post.clone(), "/api/login", Some(plain)));
    let res = res.await.unwrap();
    assert_eq!(res.status(), StatusCode::ACCEPTED);
    assert!(!res.headers().contains_key(header::SET_COOKIE));
    assert_eq!(enter(with(&used)).await.0, StatusCode::BAD_REQUEST);
    assert_eq!(
        enter(with(&app_code(&setup, 1))).await.0,
        StatusCode::NO_CONTENT
    );
    let spare = spares[0].as_str().unwrap();
    assert_eq!(
        enter(with(&spare.to_uppercase())).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(enter(with(spare)).await.0, StatusCode::BAD_REQUEST);
    let (_, v) = ask(&t.app, &anna, get.clone(), "/api/second", None).await;
    assert_eq!(v, json!({"active": true, "spares": 9, "required": false}));

    // Verlangt es ein Admin, kommt niemand ohne weiter.
    let all = |on: bool| {
        Some(
            json!({"second": on, "idle": 12, "inactive": 90, "leaked": false, "length": 12, "load": false}),
        )
    };
    let policy = |on| ask(&t.app, &t.admin, Method::PUT, "/api/limits", all(on));
    assert_eq!(policy(true).await.0, StatusCode::BAD_REQUEST);
    let (_, own_setup) = ask(&t.app, &t.admin, post.clone(), "/api/second", own.clone()).await;
    let code = Some(json!({"code": app_code(&own_setup, 0)}));
    let (_, new) = from(&t.app, &t.admin, put.clone(), "/api/second", code).await;
    let admin = new.unwrap();
    let (status, _) = ask(&t.app, &admin, put.clone(), "/api/limits", all(true)).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(bots(t.bert.clone()).await, StatusCode::FORBIDDEN);
    let (_, v) = ask(&t.app, &t.bert, get.clone(), "/api/session", None).await;
    assert_eq!(v["must"], true);
    assert_eq!(
        ask(&t.app, &t.bert, post.clone(), "/api/second", own)
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(bots(anna.clone()).await, StatusCode::OK);
    let off = Some(json!({"password": PASSWORD, "code": spares[1]}));
    let (status, _) = ask(&t.app, &anna, post.clone(), "/api/second/off", off.clone()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = ask(&t.app, &admin, put, "/api/limits", all(false)).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // Ein Link für ein neues Passwort umgeht den Code nicht.
    let (_, v) = ask(&t.app, &admin, get.clone(), "/api/users", None).await;
    let users = v["users"].as_array().unwrap();
    let user = users.iter().find(|u| u["name"] == "Anna").unwrap();
    assert_eq!(user["second"], true);
    let path = format!("/api/users/{}", user["id"].as_str().unwrap());
    let (_, v) = ask(
        &t.app,
        &admin,
        post.clone(),
        &format!("{path}/password"),
        None,
    )
    .await;
    let token = v["link"].as_str().unwrap().split_once("#reset=").unwrap().1;
    let body = json!({"token": token, "password": PASSWORD});
    let (status, new) = from(&t.app, "", post.clone(), "/api/join", Some(body)).await;
    assert_eq!((status, new), (StatusCode::NO_CONTENT, None));

    let path = format!("{path}/second");
    let remove = || ask(&t.app, &admin, Method::DELETE, &path, None);
    assert_eq!(remove().await.0, StatusCode::NO_CONTENT);
    assert_eq!(remove().await.0, StatusCode::NOT_FOUND);
    let plain = json!({"name": "anna", "password": PASSWORD});
    assert_eq!(enter(plain).await.0, StatusCode::NO_CONTENT);
    let (_, v) = ask(&t.app, &admin, get, "/api/history", None).await;
    for secret in [&setup["secret"], &spares[0], &spares[5]] {
        assert!(!v.to_string().contains(secret.as_str().unwrap()));
    }
}

/// Eine Gruppe über die Schnittstelle anlegen und ihre ID suchen.
async fn group(t: &Team, body: Value) -> String {
    let name = body["name"].clone();
    let made = ask(&t.app, &t.admin, Method::POST, "/api/groups", Some(body));
    assert_eq!(made.await.0, StatusCode::CREATED);
    let (_, all) = ask(&t.app, &t.admin, Method::GET, "/api/groups", None).await;
    let mut all = all.as_array().unwrap().iter();
    let found = all.find(|group| group["name"] == name).unwrap();
    found["id"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn groups_open_exactly_what_they_say() {
    let t = team(0).await;
    let new = Some(json!({"name": "Luna"}));
    let (_, v) = ask(&t.app, &t.admin, Method::POST, "/api/bots", new).await;
    let bot = v["id"].as_str().unwrap().to_owned();
    let plain = |name: &str, users: bool, rights: Value| {
        json!({"name": name, "note": "", "bots": 0, "users": users, "history": users,
            "rights": rights})
    };
    for rights in [json!({"gibt-es-nicht": "view"}), json!({"*": "owner"})] {
        let body = Some(plain("Falsch", false, rights));
        let (status, _) = ask(&t.app, &t.admin, Method::POST, "/api/groups", body).await;
        assert!(status.is_client_error());
    }
    let team = group(&t, plain("Team", false, json!({"*": "view"}))).await;
    let lead = group(&t, plain("Leitung", true, json!({}))).await;

    let (_, v) = ask(&t.app, &t.admin, Method::GET, "/api/users", None).await;
    let id = |name: &str| {
        let all = v["users"].as_array().unwrap();
        let user = all.iter().find(|u| u["name"] == name).unwrap();
        format!("/api/users/{}", user["id"].as_str().unwrap())
    };
    let put = |who, path: String, body: Value| {
        let app = t.app.clone();
        async move { ask(&app, who, Method::PUT, &path, Some(body)).await.0 }
    };
    let set = |groups: Value| json!({"admin": false, "bots": 0, "groups": groups});
    assert_eq!(
        put(&t.admin, id("Anna"), set(json!([team, lead]))).await,
        StatusCode::NO_CONTENT
    );
    let start = format!("/api/bots/{bot}/start");
    let (_, v) = ask(&t.app, &t.anna, Method::GET, "/api/bots", None).await;
    assert_eq!(v[0]["level"], "view");
    let (status, _) = ask(&t.app, &t.anna, Method::POST, &start, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Anna verwaltet Benutzer, aber nur im Rahmen dessen, was sie selbst darf.
    let (status, v) = ask(&t.app, &t.anna, Method::GET, "/api/users", None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(v["users"]
        .as_array()
        .unwrap()
        .iter()
        .all(|u| u["mail"].is_null()));
    let bert = id("Bert");
    assert_eq!(
        put(&t.anna, bert.clone(), set(json!([team]))).await,
        StatusCode::NO_CONTENT
    );
    for (path, body) in [
        (bert.clone(), set(json!([team, lead]))),
        (
            bert.clone(),
            json!({"admin": true, "bots": 0, "groups": [team]}),
        ),
        (
            bert.clone(),
            json!({"admin": false, "bots": 5, "groups": [team]}),
        ),
        (id("Chef"), set(json!([]))),
        (id("Anna"), set(json!([team, lead]))),
    ] {
        assert_eq!(put(&t.anna, path, body).await, StatusCode::FORBIDDEN);
    }
    for (method, path) in [
        (Method::DELETE, bert.clone()),
        (Method::POST, format!("{bert}/password")),
        (Method::DELETE, format!("{bert}/second")),
        (Method::DELETE, format!("/api/groups/{team}")),
        (Method::GET, "/api/mailer".into()),
        (Method::GET, "/api/watchers".into()),
        (Method::PUT, "/api/limits".into()),
    ] {
        let (status, _) = ask(&t.app, &t.anna, method, &path, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}");
    }
    let (status, _) = ask(&t.app, &t.anna, Method::GET, "/api/history", None).await;
    assert_eq!(status, StatusCode::OK);

    // Eine Sperre gilt sofort.
    let blocked = json!({"admin": false, "bots": 0, "groups": [team], "disabled": true});
    assert_eq!(put(&t.anna, bert, blocked).await, StatusCode::NO_CONTENT);
    let (status, _) = ask(&t.app, &t.bert, Method::GET, "/api/bots", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let enter = json!({"name": "Bert", "password": PASSWORD});
    let (status, text) = send(&t.app, request(Method::POST, "/api/login", Some(enter))).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(text.contains("gesperrt"), "{text}");
}

#[tokio::test]
async fn admins_need_two_factors_on_the_internet() {
    let manager = Manager::new(Arc::new(Fake::default()));
    let app = router(manager, Some("https://bots.example.org"));
    let setup = request(Method::POST, "/api/setup", Some(login()));
    let admin = cookie(app.clone().oneshot(setup).await.unwrap()).0;
    let (_, v) = ask(&app, &admin, Method::GET, "/api/session", None).await;
    assert_eq!(v["must"], true);
    for path in ["/api/bots", "/api/users", "/api/mailer", "/api/history"] {
        let (status, _) = ask(&app, &admin, Method::GET, path, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}");
    }
    let own = Some(json!({"password": PASSWORD}));
    let (_, setup) = ask(&app, &admin, Method::POST, "/api/second", own).await;
    let code = Some(json!({"code": app_code(&setup, 0)}));
    let (_, admin) = from(&app, &admin, Method::PUT, "/api/second", code).await;
    let (status, _) = ask(&app, &admin.unwrap(), Method::GET, "/api/bots", None).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn pages_are_locked_down_and_floods_are_stopped() {
    let manager = Manager::new(Arc::new(Fake::default()));
    let app = router(manager, Some("https://bots.example.org"));
    let res = app.clone().oneshot(request(Method::GET, "/", None));
    let res = res.await.unwrap();
    let h = |name: &str| res.headers()[name].to_str().unwrap().to_owned();
    assert!(!h("content-security-policy").contains("unsafe"));
    assert_eq!(h("cross-origin-opener-policy"), "same-origin");
    assert_eq!(h("x-content-type-options"), "nosniff");
    assert_eq!(h("cache-control"), "no-store");
    assert!(h("permissions-policy").contains("camera=()"));

    // Passkeys gelten für einen Namen, nie für eine Zahl.
    let start = |host: &'static str| {
        let mut req = request(Method::POST, "/api/passkey/start", None);
        req.headers_mut()
            .insert(header::HOST, host.parse().unwrap());
        send(&app, req)
    };
    assert_eq!(start("127.0.0.1:9090").await.0, StatusCode::BAD_REQUEST);
    let (status, text) = start("localhost:9090").await;
    assert_eq!(status, StatusCode::OK);
    assert!(text.contains("\"rpId\":\"localhost\""), "{text}");
    let ip = "203.0.113.7";
    let (_, text) = send(&app, outside("/api/passkey/start", ip, json!({}))).await;
    assert!(text.contains("\"rpId\":\"bots.example.org\""), "{text}");

    // Wer sein Passwort vergessen hat, bekommt immer dieselbe Antwort.
    for name in ["Chef", "niemand"] {
        let ask = outside("/api/forgot", ip, json!({"name": name}));
        assert_eq!(send(&app, ask).await, (StatusCode::ACCEPTED, String::new()));
    }

    let bad = json!({"token": "x", "name": "Anna", "password": PASSWORD});
    let mut stopped = 0;
    for _ in 0..40 {
        let (status, _) = send(&app, outside("/api/join", ip, bad.clone())).await;
        stopped += u32::from(status == StatusCode::TOO_MANY_REQUESTS);
    }
    assert!((10..20).contains(&stopped), "{stopped}");
    let other = outside("/api/join", "198.51.100.9", bad);
    assert_eq!(send(&app, other).await.0, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn monitoring_reads_with_its_own_key_only() {
    let t = team(0).await;
    let new = Some(json!({"name": "Luna"}));
    ask(&t.app, &t.admin, Method::POST, "/api/bots", new).await;
    let body = Some(json!({"name": "Checkmk"}));
    let (_, v) = ask(&t.app, &t.admin, Method::POST, "/api/watchers", body).await;
    let key = v["token"].as_str().unwrap().to_owned();
    let (_, all) = ask(&t.app, &t.admin, Method::GET, "/api/watchers", None).await;
    assert!(!all.to_string().contains(&key));
    let read = |path: &str, key: &str| {
        let mut req = request(Method::GET, path, None);
        let value = format!("Bearer {key}").parse().unwrap();
        req.headers_mut().insert(header::AUTHORIZATION, value);
        let app = t.app.clone();
        async move { send(&app, req).await }
    };
    let path = "/api/monitoring/checkmk";
    let (status, text) = read(path, &key).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        text.starts_with("<<<local:sep(0)>>>\n0 \"Discord BMI\" "),
        "{text}"
    );
    assert!(
        text.contains("0 \"Discord Bot Luna\" - Absichtlich gestoppt"),
        "{text}"
    );
    let id = all[0]["id"].as_str().unwrap();
    assert_eq!(read(path, id).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(read("/api/bots", &key).await.0, StatusCode::UNAUTHORIZED);
    let gone = format!("/api/watchers/{id}");
    ask(&t.app, &t.admin, Method::DELETE, &gone, None).await;
    assert_eq!(read(path, &key).await.0, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn devices_are_listed_and_can_be_signed_out_one_by_one() {
    let t = team(0).await;
    let enter = json!({"name": "Anna", "password": PASSWORD});
    let res = t
        .app
        .clone()
        .oneshot(request(Method::POST, "/api/login", Some(enter)));
    let phone = cookie(res.await.unwrap()).0;
    let (_, v) = ask(&t.app, &phone, Method::GET, "/api/seats", None).await;
    let all = v.as_array().unwrap();
    assert_eq!((all.len(), &all[0]["own"]), (2, &json!(true)));
    let old = format!("/api/seats/{}", all[1]["id"].as_str().unwrap());
    let end = |who| ask(&t.app, who, Method::DELETE, &old, None);
    assert_eq!(end(&t.bert).await.0, StatusCode::NOT_FOUND);
    assert_eq!(end(&phone).await.0, StatusCode::NO_CONTENT);
    let (status, _) = ask(&t.app, &t.anna, Method::GET, "/api/bots", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn codes_cannot_be_guessed_from_many_addresses() {
    let manager = Manager::new(Arc::new(Fake::default()));
    let app = router(manager, Some("https://bots.example.org"));
    let res = app
        .clone()
        .oneshot(request(Method::POST, "/api/setup", Some(login())));
    let admin = cookie(res.await.unwrap()).0;
    let own = Some(json!({"password": PASSWORD}));
    let (_, setup) = ask(&app, &admin, Method::POST, "/api/second", own).await;
    let code = Some(json!({"code": app_code(&setup, 0)}));
    from(&app, &admin, Method::PUT, "/api/second", code).await;
    let with = |code: &str| json!({"name": "Chef", "password": PASSWORD, "code": code});
    for n in 0..5 {
        let ip = format!("203.0.113.{n}");
        let (status, _) = send(&app, outside("/api/login", &ip, with("abc"))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    let right = with(&app_code(&setup, 1));
    let (status, _) = send(&app, outside("/api/login", "203.0.113.99", right)).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn history_names_the_bot_even_after_its_removal() {
    let t = team(1).await;
    let new = Some(json!({"name": "Luna"}));
    let (_, v) = ask(&t.app, &t.anna, Method::POST, "/api/bots", new).await;
    let bot = format!("/api/bots/{}", v["id"].as_str().unwrap());
    let secret = token(7);
    let body = Some(json!({"token": secret}));
    let calls = [
        (Method::PUT, format!("{bot}/token"), body, StatusCode::OK),
        (
            Method::PUT,
            format!("{bot}/token"),
            Some(json!({"token": "x"})),
            StatusCode::BAD_REQUEST,
        ),
        (Method::POST, format!("{bot}/start"), None, StatusCode::OK),
        (Method::DELETE, bot, None, StatusCode::NO_CONTENT),
    ];
    for (method, uri, body, expected) in calls {
        let (status, _) = ask(&t.app, &t.anna, method, &uri, body).await;
        assert_eq!(status, expected, "{uri}");
    }
    let (_, v) = ask(&t.app, &t.admin, Method::GET, "/api/history", None).await;
    let all = v.as_array().unwrap();
    let whats: Vec<_> = all
        .iter()
        .take(4)
        .map(|e| e["what"].as_str().unwrap())
        .collect();
    let expected = [
        "Bot gelöscht",
        "Bot gestartet",
        "Token geändert",
        "Bot erstellt",
    ];
    assert_eq!(whats, expected);
    assert!(all
        .iter()
        .take(4)
        .all(|e| e["bot"] == "Luna" && e["who"] == "Anna"));
    assert!(!v.to_string().contains(&secret));
}

/// Antwort der öffentlichen Seite, ohne Anmeldung und mit fremdem Host.
async fn visit(page: &Router, method: Method, path: &str) -> (StatusCode, String) {
    let req = Request::builder().method(method).uri(path);
    let req = req.header(header::HOST, "status.example.org");
    send(page, req.body(Body::empty()).unwrap()).await
}

/// Was die Seite der Warteschlange fragt. Ohne `body` nur der Stand.
async fn at_queue(page: &Router, key: &str, body: Option<Value>) -> (StatusCode, Value) {
    let method = if body.is_some() { "POST" } else { "GET" };
    let req = Request::builder().method(method).uri("/queue.json");
    let req = req.header("x-bmi-queue", key);
    let req = req.header(header::CONTENT_TYPE, "application/json");
    let body = body.map_or(Body::empty(), |body| Body::from(body.to_string()));
    let res = page.clone().oneshot(req.body(body).unwrap()).await.unwrap();
    assert_eq!(res.headers()[header::CACHE_CONTROL], "no-store");
    let status = res.status();
    let text = to_bytes(res.into_body(), 1 << 20).await.unwrap();
    (status, serde_json::from_slice(&text).unwrap_or_default())
}

#[tokio::test]
async fn guests_reach_the_queue_only_with_a_valid_link() {
    let fake = Arc::new(Fake::default());
    let manager = Manager::new(fake.clone());
    let monitor = Monitor::in_memory(manager.clone(), uptime::discord());
    let access = web::Access::new(Auth::in_memory(), None).unwrap();
    let app = web::router(manager.clone(), access.clone(), monitor.clone());
    let page = web::status_page(monitor.clone(), access);
    let req = request(Method::POST, "/api/setup", Some(login()));
    let admin = cookie(app.clone().oneshot(req).await.unwrap()).0;
    let new = Some(json!({"name": "Luna", "token": token(1), "modules": ["music", "ping"]}));
    let (_, v) = ask(&app, &admin, Method::POST, "/api/bots", new).await;
    let id = v["id"].as_str().unwrap().to_owned();
    manager.start(&id).await.unwrap();
    while manager.list()[0].status != Status::Online {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let session = fake.session.lock().unwrap().clone().unwrap();
    session.identify(7);
    session.update(|l| {
        l.application_id = Some("42".into());
        l.guild_available(5, "Geheimer Server".into());
    });
    let base = format!("/api/bots/{id}/servers/5/queue");
    let run = |method, path: String, body| {
        let (app, admin) = (app.clone(), admin.clone());
        async move { ask(&app, &admin, method, &path, body).await }
    };
    let link = |name: &str, level: &str, days: u32, listed: bool| {
        Some(json!({"name": name, "level": level, "days": days, "listed": listed}))
    };
    for bad in [
        link("", "look", 1, false),
        link(&"x".repeat(41), "look", 1, false),
        link("x", "look", 0, false),
        link("x", "look", 366, false),
        // Fremde sollen anderen nicht die Musik abstellen.
        link("x", "steer", 1, true),
    ] {
        let (status, _) = run(Method::POST, base.clone(), bad.clone()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad:?}");
    }
    let odd = run(Method::POST, base.clone(), link("x", "owner", 1, false)).await;
    assert_eq!(odd.0, StatusCode::UNPROCESSABLE_ENTITY);
    let foreign = format!("/api/bots/{id}/servers/6/queue");
    let (status, _) = run(Method::POST, foreign, link("x", "look", 1, false)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, v) = run(Method::POST, base.clone(), link("Party", "wish", 7, false)).await;
    assert_eq!(status, StatusCode::OK, "{v}");
    let (key, own) = (v["key"].as_str().unwrap(), &v["links"][0]);
    let number = own["id"].as_str().unwrap().to_owned();
    assert_eq!(
        (key.len(), &v["start"]),
        (64, &json!("http://127.0.0.1:9091/musik#"))
    );
    let (_, again) = run(Method::GET, base.clone(), None).await;
    assert!(!again.to_string().contains(key), "nur einmal zu sehen");

    // Der Bot ist hier nicht wirklich bei Discord. Weiter kommt nur, wer hinein darf.
    let offline = StatusCode::CONFLICT;
    assert_eq!(at_queue(&page, key, None).await.0, offline);
    for wrong in [
        "",
        "x",
        &number,
        &key[1..],
        &"0".repeat(64),
        &format!("{key}0"),
    ] {
        let (status, _) = at_queue(&page, wrong, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{wrong}");
    }
    let play = |query: &str| Some(json!({"action": "play", "query": query}));
    assert_eq!(at_queue(&page, key, play("Lied")).await.0, offline);
    let inside = at_queue(&page, key, play("http://127.0.0.1:9090/")).await;
    assert_eq!(inside.0, StatusCode::BAD_REQUEST);
    for order in ["pause", "resume", "skip", "shuffle"] {
        let (status, _) = at_queue(&page, key, Some(json!({ "action": order }))).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{order}");
    }
    let stop = at_queue(&page, key, Some(json!({"action": "stop"}))).await;
    assert_eq!(stop.0, StatusCode::UNPROCESSABLE_ENTITY);
    let much = at_queue(&page, key, play(&"x".repeat(3000))).await;
    assert_eq!(much.0, StatusCode::PAYLOAD_TOO_LARGE);
    // Der Link gilt nur hier, nicht am Dashboard.
    let req = Request::get("/api/bots").header("x-bmi-queue", key);
    let req = req.header(header::HOST, "127.0.0.1:9090");
    let res = app.clone().oneshot(req.body(Body::empty()).unwrap()).await;
    assert_eq!(res.unwrap().status(), StatusCode::UNAUTHORIZED);
    // Zu viele Wünsche von einer Adresse.
    let mut last = StatusCode::OK;
    for _ in 0..6 {
        last = at_queue(&page, key, play("Lied")).await.0;
    }
    assert_eq!(last, StatusCode::TOO_MANY_REQUESTS);

    // Für alle offen, aber erst, wenn der Bot auf der Statusseite steht.
    let (_, v) = run(Method::POST, base.clone(), link("Alle", "look", 1, true)).await;
    let open = v["key"].as_str().unwrap().to_owned();
    assert_eq!(at_queue(&page, &open, None).await.0, StatusCode::NOT_FOUND);
    let public = format!("/api/bots/{id}/uptime/public");
    run(Method::PUT, public.clone(), Some(json!({"shown": true}))).await;
    assert_eq!(at_queue(&page, &open, None).await.0, offline);
    let status_page = || async {
        let (_, text) = visit(&page, Method::GET, "/status.json").await;
        serde_json::from_str::<Value>(&text).unwrap()["bots"][0].clone()
    };
    assert_eq!(status_page().await["queue"], open);
    let refused = at_queue(&page, &open, play("Lied")).await;
    assert_eq!(refused.0, StatusCode::FORBIDDEN);

    // Mehr Angaben gibt es nur auf Wunsch, einzeln und ohne Namen von Servern.
    let more = json!({"shown": true, "extras": ["servers", "modules", "invite", "servers"], "about": " Hallo "});
    let (status, v) = run(Method::PUT, public.clone(), Some(more)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        v["details"]["extras"],
        json!(["servers", "modules", "invite"])
    );
    let bot = status_page().await;
    assert_eq!(
        (&bot["servers"], &bot["about"]),
        (&json!(1), &json!("Hallo"))
    );
    assert_eq!(bot["modules"].as_array().unwrap().len(), 2);
    let invite = bot["invite"].as_str().unwrap();
    assert!(invite.starts_with("https://discord.com/oauth2/authorize?client_id=42&scope=bot"));
    for hidden in ["members", "latency", "since", "commands", "picture", "song"] {
        assert!(bot.get(hidden).is_none(), "{hidden}");
    }
    assert!(!bot.to_string().contains("Geheimer Server"));
    for bad in [
        json!({"shown": true, "extras": ["token"]}),
        json!({"shown": true, "about": "x".repeat(301)}),
    ] {
        assert!(run(Method::PUT, public.clone(), Some(bad))
            .await
            .0
            .is_client_error());
    }
    // Ein einzelner Schalter lässt den Rest, wie er ist.
    run(Method::PUT, public.clone(), Some(json!({"shown": false}))).await;
    assert_eq!(at_queue(&page, &open, None).await.0, StatusCode::NOT_FOUND);
    run(Method::PUT, public, Some(json!({"shown": true}))).await;
    assert_eq!(status_page().await["about"], "Hallo");

    // Gelöscht heißt sofort zu.
    let path = format!("{base}/{number}");
    assert_eq!(
        run(Method::DELETE, path.clone(), None).await.0,
        StatusCode::OK
    );
    assert_eq!(
        run(Method::DELETE, path, None).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(at_queue(&page, key, None).await.0, StatusCode::NOT_FOUND);
    let (_, history) = run(Method::GET, "/api/history".into(), None).await;
    let history = history.to_string();
    assert!(history.contains("Musik-Link angelegt") && !history.contains(key));
    // Mit dem Bot gehen auch seine Links.
    run(Method::DELETE, format!("/api/bots/{id}"), None).await;
    monitor.tick(1_750_000_000).await;
    assert_eq!(at_queue(&page, &open, None).await.0, StatusCode::NOT_FOUND);
}

async fn visit_raw(page: &Router, path: &str) -> StatusCode {
    let req = request(Method::GET, path, None);
    page.clone().oneshot(req).await.unwrap().status()
}

#[tokio::test]
async fn status_page_shows_only_what_the_owner_published() {
    let manager = Manager::new(Arc::new(Fake::default()));
    let sent = Arc::new(Mutex::new(vec![]));
    let log = sent.clone();
    let post: uptime::Post = Arc::new(move |hook, text| {
        let gone = hook.expose().contains("/404/");
        log.lock().unwrap().push(text);
        async move {
            if gone {
                Err(uptime::Refused::Gone)
            } else {
                Ok(())
            }
        }
        .boxed()
    });
    let monitor = Monitor::in_memory(manager.clone(), post);
    let access = web::Access::new(Auth::in_memory(), None).unwrap();
    let app = web::router(manager.clone(), access.clone(), monitor.clone());
    let page = web::status_page(monitor.clone(), access.clone());
    let req = request(Method::POST, "/api/setup", Some(login()));
    let admin = cookie(app.clone().oneshot(req).await.unwrap()).0;
    let new =
        |name: &str, n| Some(json!({"name": name, "token": token(n), "rules": "Hausordnung"}));
    let (_, shown) = ask(&app, &admin, Method::POST, "/api/bots", new("Nova", 1)).await;
    ask(&app, &admin, Method::POST, "/api/bots", new("Geheim", 2)).await;
    let id = shown["id"].as_str().unwrap();
    let base = format!("/api/bots/{id}/uptime");
    let run = |method, end: &str, body| {
        let (app, admin, uri) = (app.clone(), admin.clone(), format!("{base}{end}"));
        async move { ask(&app, &admin, method, &uri, body).await }
    };
    let bots = || async {
        let (status, body) = visit(&page, Method::GET, "/status.json").await;
        assert_eq!(status, StatusCode::OK);
        serde_json::from_str::<Value>(&body).unwrap()["bots"].clone()
    };

    monitor.tick(1_750_000_000).await;
    assert_eq!(bots().await, json!([]));
    let (status, v) = run(Method::PUT, "/public", Some(json!({"shown": true}))).await;
    assert_eq!(
        (status, &v["details"]["shown"]),
        (StatusCode::OK, &json!(true))
    );
    assert_eq!(v["link"], format!("http://127.0.0.1:9091/{id}"));
    let all = bots().await;
    assert_eq!(
        (all.as_array().unwrap().len(), &all[0]["name"]),
        (1, &json!("Nova"))
    );
    assert_eq!(all[0]["state"], "stopped");
    let mut keys: Vec<_> = all[0].as_object().unwrap().keys().cloned().collect();
    keys.sort();
    assert_eq!(
        keys,
        [
            "days",
            "id",
            "incidents",
            "name",
            "outages",
            "state",
            "uptime"
        ]
    );

    // Läuft der Bot, zählt die Zeit bis zur nächsten Messung.
    manager.start(id).await.unwrap();
    while manager.list().iter().all(|b| b.status != Status::Online) {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    monitor.tick(1_750_000_015).await;
    monitor.tick(1_750_000_030).await;
    let all = bots().await;
    assert_eq!(
        (&all[0]["state"], &all[0]["uptime"]),
        (&json!("online"), &json!(100.0))
    );

    let title = |t: &str| Some(json!({"kind": "maintenance", "title": t, "text": "<b>x</b>"}));
    assert_eq!(
        run(Method::POST, "/incidents", title(" ")).await.0,
        StatusCode::BAD_REQUEST
    );
    let long = "x".repeat(101);
    assert_eq!(
        run(Method::POST, "/incidents", title(&long)).await.0,
        StatusCode::BAD_REQUEST
    );
    let (status, v) = run(Method::POST, "/incidents", title("Umzug")).await;
    assert_eq!(status, StatusCode::OK);
    let number = v["details"]["incidents"][0]["id"].as_i64().unwrap();
    assert_eq!(bots().await[0]["incidents"][0]["title"], "Umzug");
    let end = format!("/incidents/{number}/end");
    assert_eq!(run(Method::POST, &end, None).await.0, StatusCode::OK);
    assert_eq!(run(Method::POST, &end, None).await.0, StatusCode::NOT_FOUND);
    assert!(bots().await[0]["incidents"][0]["ended"].is_i64());
    // Die Meldung eines Bots lässt sich nicht über einen anderen ändern.
    let other = manager
        .list()
        .into_iter()
        .find(|b| b.name == "Geheim")
        .unwrap()
        .id;
    let uri = format!("/api/bots/{other}/uptime/incidents/{number}");
    let (status, _) = ask(&app, &admin, Method::DELETE, &uri, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = run(Method::DELETE, &format!("/incidents/{number}"), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        run(Method::DELETE, "/incidents/x", None).await.0,
        StatusCode::NOT_FOUND
    );

    // Der Webhook gilt erst nach einer Testnachricht und kommt nie zurück.
    let key = "geheim-".repeat(8);
    let hook =
        |id: &str| Some(json!({"url": format!("https://discord.com/api/webhooks/{id}/{key}")}));
    let (status, v) = run(Method::PUT, "/webhook", hook("404")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(!v.to_string().contains("geheim-"));
    let (_, v) = run(Method::GET, "", None).await;
    assert_eq!(v["details"]["hook"], false);
    let bad = Some(json!({"url": "http://127.0.0.1:9090/api/bots"}));
    assert_eq!(
        run(Method::PUT, "/webhook", bad).await.0,
        StatusCode::BAD_REQUEST
    );
    let (status, v) = run(Method::PUT, "/webhook", hook("5")).await;
    assert_eq!(
        (status, &v["details"]["hook"]),
        (StatusCode::OK, &json!(true))
    );
    assert!(!v.to_string().contains("geheim-"));
    assert_eq!(sent.lock().unwrap().len(), 2);
    let (_, v) = run(Method::PUT, "/webhook", Some(json!({"url": ""}))).await;
    assert_eq!(v["details"]["hook"], false);

    // Auf dem öffentlichen Port gibt es weder Dashboard noch Schreibzugriff.
    for path in ["/api/bots", "/api/session", "/api/login"] {
        let (status, body) = visit(&page, Method::GET, path).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
        assert!(!body.contains("Nova"));
    }
    for path in ["/", "/status.json", id] {
        let path = format!("/{}", path.trim_start_matches('/'));
        let (status, _) = visit(&page, Method::POST, &path).await;
        assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED, "{path}");
    }
    for path in ["/", "/status.css", "/status.js", "/theme.js", "/icon.svg"] {
        let (status, body) = visit(&page, Method::GET, path).await;
        assert_eq!(status, StatusCode::OK, "{path}");
        assert!(!body.contains("Geheim") && !body.contains("Hausordnung"));
    }
    // Ein nicht freigegebener Bot sieht genauso aus wie einer, den es nicht gibt.
    let nobody = visit(&page, Method::GET, "/irgendwas").await;
    assert_eq!(nobody.0, StatusCode::NOT_FOUND);
    for bot in manager.list() {
        let found = visit(&page, Method::GET, &format!("/{}", bot.id)).await;
        match bot.name.as_str() {
            "Nova" => assert_eq!(found.0, StatusCode::OK),
            _ => assert_eq!(found, nobody),
        }
    }
    run(Method::PUT, "/public", Some(json!({"shown": false}))).await;
    assert_eq!(bots().await, json!([]));
}

#[tokio::test]
async fn music_upload_needs_an_owner_and_known_server() {
    let (app, fake, _) = app().await;
    let id = create(&app, "a", 1).await;
    let bot = format!("/api/bots/{id}");
    let own = format!("{bot}/music/cookies");
    let guild = format!("{bot}/servers/5/music/cookies");
    let (status, _) = call(&app, Method::GET, &guild, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    call(&app, Method::POST, &format!("{bot}/start"), None).await;
    wait_for(&app, "online").await;
    let session = fake.session.lock().unwrap().clone().unwrap();
    session.identify(1);
    session.update(|l| l.guild_available(5, "Fünf".into()));
    for path in ["/api/music/cookies", &own, &guild] {
        let (status, key) = call(&app, Method::POST, path, Some(json!({}))).await;
        assert_eq!(status, StatusCode::OK, "{key}");
        assert_eq!(key["version"], 1);
        assert!(key["id"].is_string() && key["key"].is_string());
        let plain = ".example.org\tTRUE\t/\tTRUE\t1893456000\tTEST\tPLATZHALTER";
        let (status, response) = call(&app, Method::PUT, path, Some(json!(plain))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(!response.to_string().contains("PLATZHALTER"));
    }
    let (status, v) = call(&app, Method::GET, &guild, None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(v["saved"].is_null() && v["source"].is_string());
    call(&app, Method::POST, &format!("{bot}/stop"), None).await;
}

#[tokio::test]
async fn cookies_are_checked_and_never_repeated() {
    let (app, _, _) = app().await;
    let path = "/api/music/cookies";
    let line = ".youtube.com\tTRUE\t/\tTRUE\t1893456000\tSID\tGEHEIM";
    let foreign = request(Method::PUT, path, Some(json!(line)));
    let (mut parts, body) = foreign.into_parts();
    let origin = "https://example.org".parse().unwrap();
    parts.headers.insert(header::ORIGIN, origin);
    let foreign = Request::from_parts(parts, body);
    assert_eq!(send(&app, foreign).await.0, StatusCode::FORBIDDEN);
    for bad in [
        json!(""),
        json!("SID=GEHEIM"),
        json!("[{\"value\": \"GEHEIM\"}]"),
        json!(format!("{line}\n--exec\tGEHEIM")),
        json!({"text": "GEHEIM"}),
    ] {
        let (status, v) = call(&app, Method::PUT, path, Some(bad)).await;
        assert!(status.is_client_error(), "{v}");
        assert!(v["error"].is_string() && !v.to_string().contains("GEHEIM"));
    }
    let large = json!("\t".repeat(1024 * 1024));
    let (status, _) = call(&app, Method::PUT, path, Some(large)).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    // Es gibt nur diese eine Angabe.
    let (status, v) = call(&app, Method::GET, path, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(v.as_object().unwrap().keys().collect::<Vec<_>>(), ["saved"]);
}

/// Dashboard, „Von außen“ und das Fenster des Bots nennen denselben Link.
#[tokio::test]
async fn the_public_link_is_the_one_visitors_can_open() {
    for (domain, status_domain) in [(false, false), (true, false), (true, true), (false, true)] {
        let manager = Manager::new(Arc::new(Fake::default()));
        let monitor = Monitor::in_memory(manager.clone(), uptime::discord());
        let access = web::Access::new(Auth::in_memory(), None).unwrap();
        let app = web::router(manager, access.clone(), monitor.clone());
        let req = request(Method::POST, "/api/setup", Some(login()));
        let admin = cookie(app.clone().oneshot(req).await.unwrap()).0;
        let new = json!({"name": "Bot", "modules": []});
        let (_, bot) = ask(&app, &admin, Method::POST, "/api/bots", Some(new)).await;
        let id = bot["id"].as_str().unwrap().to_owned();
        // Ueber das Internet brauchen Admins einen zweiten Faktor.
        let own = Some(json!({ "password": PASSWORD }));
        let (_, setup) = ask(&app, &admin, Method::POST, "/api/second", own).await;
        let code = Some(json!({"code": app_code(&setup, 0)}));
        let (_, admin) = from(&app, &admin, Method::PUT, "/api/second", code).await;
        let admin = admin.unwrap();
        access.move_to(domain.then(|| "bots.example.org".into()));
        monitor.move_to(status_domain.then(|| "https://status.example.org".into()));

        for front in ["login", "bots", "about", "bots", "login"] {
            let body = Some(json!({ "front": front }));
            let (status, _) = ask(&app, &admin, Method::PUT, "/api/front", body).await;
            assert_eq!(status, StatusCode::NO_CONTENT);
            let (all, link, local, dashboard) = match (status_domain, domain && front == "bots") {
                (true, _) => {
                    let all = "https://status.example.org";
                    (all, format!("{all}/{id}"), false, false)
                }
                (false, true) => {
                    let all = "https://bots.example.org";
                    (all, format!("{all}/bot/{id}"), false, true)
                }
                _ => {
                    let all = "http://127.0.0.1:9091";
                    (all, format!("{all}/{id}"), true, false)
                }
            };
            let path = format!("/api/bots/{id}/uptime");
            let (_, v) = ask(&app, &admin, Method::GET, &path, None).await;
            assert_eq!(
                (&v["link"], &v["all"], &v["local"]),
                (&json!(link), &json!(all), &json!(local)),
                "{front}"
            );
            let (_, v) = ask(&app, &admin, Method::GET, "/api/outside", None).await;
            let start = v["bot"].as_str().unwrap();
            assert_eq!(format!("{start}{id}"), link);
            assert_eq!(
                (&v["status"], &v["local"], &v["front"]),
                (&json!(all), &json!(local), &json!(dashboard))
            );
            // Feeds bleiben an der Adresse der Statusseite.
            let home = match status_domain {
                true => "https://status.example.org",
                false => "http://127.0.0.1:9091",
            };
            assert_eq!(v["home"], home);
            assert_eq!(v["inside"], !status_domain);
        }
    }
}

#[tokio::test]
async fn visitors_see_the_start_page_an_admin_chose() {
    let manager = Manager::new(Arc::new(Fake::default()));
    let monitor = Monitor::in_memory(manager.clone(), uptime::discord());
    let access = web::Access::new(Auth::in_memory(), None).unwrap();
    let app = web::router(manager, access.clone(), monitor.clone());
    let form = |text: &str| text.contains("id=\"gateForm\"");
    // Vor dem ersten Konto gibt es nur die Einrichtung, und niemand kann etwas umstellen.
    assert!(form(&send(&app, request(Method::GET, "/", None)).await.1));
    let about = json!({"front": "about"});
    let req = request(Method::PUT, "/api/front", Some(about.clone()));
    assert_eq!(send(&app, req).await.0, StatusCode::UNAUTHORIZED);

    let req = request(Method::POST, "/api/setup", Some(login()));
    let admin = cookie(app.clone().oneshot(req).await.unwrap()).0;
    let new = json!({"name": "Geheim", "modules": []});
    let (_, bot) = ask(&app, &admin, Method::POST, "/api/bots", Some(new)).await;
    let id = bot["id"].as_str().unwrap().to_owned();
    let one = format!("/bot/{id}");
    let picture = format!("/bild/{id}");
    let (_, v) = ask(&app, &admin, Method::GET, "/api/front", None).await;
    assert_eq!(v, json!({"front": "login"}));
    assert!(form(&send(&app, request(Method::GET, "/", None)).await.1));

    // Nur der Name: Bots verraet hier nichts, auch nicht ueber eine erratene Adresse.
    let (status, _) = ask(&app, &admin, Method::PUT, "/api/front", Some(about)).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, text) = send(&app, request(Method::GET, "/", None)).await;
    assert!(!form(&text) && text.contains("href=\"/anmelden\"") && !text.contains("Geheim"));
    assert!(!text.contains("<!-- links"));
    for path in ["/status.json", &one, &picture, "/bot/x"] {
        let (status, text) = send(&app, request(Method::GET, path, None)).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
        assert!(!text.contains("Geheim"), "{path}");
    }
    // Die Anmeldung bleibt erreichbar, und wer angemeldet ist, landet im Dashboard.
    assert!(form(
        &send(&app, request(Method::GET, "/anmelden", None)).await.1
    ));
    assert!(form(
        &send(&app, request(Method::GET, "/?code=1&state=2", None))
            .await
            .1
    ));
    let mut req = request(Method::GET, "/", None);
    req.headers_mut()
        .insert(header::COOKIE, admin.parse().unwrap());
    assert!(form(&send(&app, req).await.1));

    let bots = json!({"front": "bots"});
    ask(&app, &admin, Method::PUT, "/api/front", Some(bots)).await;
    let (_, text) = send(&app, request(Method::GET, "/", None)).await;
    assert!(
        !form(&text) && text.contains("data-bots=\"/bot/\"") && text.contains("href=\"/anmelden\"")
    );
    // Was nicht freigegeben ist, bleibt verborgen.
    monitor.tick(1_750_000_000).await;
    let (status, text) = send(&app, request(Method::GET, "/status.json", None)).await;
    assert!(
        status == StatusCode::OK && !text.contains("Geheim"),
        "{text}"
    );
    assert_eq!(visit_raw(&app, &one).await, StatusCode::NOT_FOUND);
    let path = format!("/api/bots/{id}/uptime/public");
    let (status, _) = ask(
        &app,
        &admin,
        Method::PUT,
        &path,
        Some(json!({"shown": true})),
    )
    .await;
    assert!(status.is_success());
    monitor.tick(1_750_000_060).await;
    assert!(send(&app, request(Method::GET, "/status.json", None))
        .await
        .1
        .contains("Geheim"));
    assert_eq!(visit_raw(&app, &one).await, StatusCode::OK);
    for file in ["/status.js", "/status.css", "/theme.js"] {
        assert_eq!(visit_raw(&app, file).await, StatusCode::OK, "{file}");
    }
    // Alles andere braucht weiter eine Anmeldung.
    for path in ["/api/bots", "/api/front", "/bot/x/y", "/bild/x/y", "/bot/"] {
        assert_ne!(visit_raw(&app, path).await, StatusCode::OK, "{path}");
    }
    let wrong = json!({"front": "alles"});
    let (status, _) = ask(&app, &admin, Method::PUT, "/api/front", Some(wrong)).await;
    assert!(status.is_client_error());
}
