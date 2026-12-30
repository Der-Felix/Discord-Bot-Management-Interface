//! Gemeinsames der Tests mit einer echten Datenbank: ein eigener Ordner je Test, ein
//! vollstaendiges Dashboard ohne Netz und der Vergleich zweier Datenbanken.

// Jedes Testprogramm nutzt nur einen Teil davon.
#![allow(dead_code)]

pub mod old;

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    body::{to_bytes, Body},
    http::{header, Method, Request, StatusCode},
    Router,
};
use bot_manager::{
    auth::Auth,
    fleet::Bots,
    manager::{Connector, Exit, Manager, Session, Status},
    metrics::Metrics,
    state,
    uptime::{self, Monitor},
    web,
};
use futures::{future::BoxFuture, FutureExt};
use rusqlite::{types::Value as Cell, Connection};
use serde_json::{json, Value};
use tower::ServiceExt;

pub const PASSWORD: &str = "nur für die Tests";

/// Eigener Ordner im Temp-Verzeichnis, der mit dem Test verschwindet.
pub struct Folder(pub PathBuf);

impl Folder {
    pub fn new() -> Self {
        let name = format!("discord-bmi-{}", uuid::Uuid::new_v4());
        let folder = std::env::temp_dir().join(name);
        std::fs::create_dir(&folder).unwrap();
        Self(folder)
    }

    pub fn db(&self) -> PathBuf {
        self.0.join("discord-bmi.db")
    }

    /// Die Kopie, die vor einem Update entsteht.
    pub fn kept(&self) -> PathBuf {
        self.0.join("backups").join("discord-bmi-vor-update.db")
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// ---------------------------------------------------------------- Datenbanken vergleichen

/// Eine Tabelle als Text, die Zeilen sortiert.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    pub columns: Vec<String>,
    pub rows: Vec<String>,
}

pub type Dump = BTreeMap<String, Table>;

fn rows(db: &Connection, table: &str, columns: &[String]) -> Vec<String> {
    let names: Vec<_> = columns.iter().map(|name| format!("\"{name}\"")).collect();
    let query = format!("SELECT {} FROM \"{table}\"", names.join(", "));
    let mut query = db.prepare(&query).unwrap();
    let found = query.query_map([], |row| {
        let cells: Result<Vec<Cell>, _> = (0..columns.len()).map(|n| row.get(n)).collect();
        Ok(format!("{:?}", cells?))
    });
    let mut found: Vec<_> = found.unwrap().map(Result::unwrap).collect();
    found.sort();
    found
}

/// Der ganze Inhalt.
pub fn dump(file: &Path) -> Dump {
    let db = Connection::open(file).unwrap();
    let query = "SELECT name FROM sqlite_schema WHERE type = 'table' AND name NOT LIKE 'sqlite_%'";
    let mut query = db.prepare(query).unwrap();
    let tables = query.query_map([], |row| row.get::<_, String>(0)).unwrap();
    tables
        .map(|table| {
            let table = table.unwrap();
            let all = db.prepare(&format!("SELECT * FROM \"{table}\"")).unwrap();
            let columns: Vec<_> = all.column_names().map(str::to_owned).collect();
            let rows = rows(&db, &table, &columns);
            (table, Table { columns, rows })
        })
        .collect()
}

/// Dieselbe Tabelle, aber nur mit diesen Spalten.
pub fn only(file: &Path, table: &str, columns: &[String]) -> Vec<String> {
    rows(&Connection::open(file).unwrap(), table, columns)
}

/// Der Aufbau ohne den Inhalt: jede Tabelle und jeder Index, wie sie angelegt wurden.
pub fn shape(file: &Path) -> BTreeMap<String, String> {
    let db = Connection::open(file).unwrap();
    let query = "SELECT type || ' ' || name, sql FROM sqlite_schema WHERE sql IS NOT NULL";
    let mut query = db.prepare(query).unwrap();
    let all = query.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    });
    let tidy = |sql: String| sql.split_whitespace().collect::<Vec<_>>().join(" ");
    all.unwrap()
        .map(|found| found.map(|(name, sql)| (name, tidy(sql))).unwrap())
        .collect()
}

pub fn version(file: &Path) -> i64 {
    let db = Connection::open(file).unwrap();
    db.query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap()
}

pub fn execute(file: &Path, sql: &str) {
    Connection::open(file).unwrap().execute_batch(sql).unwrap();
}

/// Legt eine geschlossene Datenbank beiseite, so wie es jemand von Hand taete. Windows gibt
/// Dateien nach dem Schliessen manchmal erst kurz danach frei.
pub fn put_aside(file: &Path) {
    for end in ["", "-wal", "-shm"] {
        let mut from = file.as_os_str().to_owned();
        from.push(end);
        let from = PathBuf::from(from);
        let mut to = from.clone().into_os_string();
        to.push(".weg");
        let mut tries = 0;
        while from.exists() {
            match std::fs::rename(&from, &to) {
                Ok(()) => break,
                Err(e) if tries >= 100 => panic!("{from:?} ist noch in Benutzung: {e}"),
                Err(_) => std::thread::sleep(Duration::from_millis(50)),
            }
            tries += 1;
        }
    }
}

// ---------------------------------------------------------------- Dashboard

/// Geht sofort online und merkt sich, mit welchem Token.
#[derive(Default)]
pub struct Fake {
    pub tokens: Mutex<Vec<String>>,
}

impl Connector for Fake {
    fn run(&self, session: Session) -> BoxFuture<'static, Exit> {
        let token = session.bot.token().map(|token| token.expose().to_owned());
        self.tokens.lock().unwrap().extend(token);
        async move {
            session.update(|live| {
                live.status = Status::Online;
                live.error = None;
                live.guilds = Some(3);
            });
            session.cancelled().await;
            Exit::Retry("Gestoppt".into())
        }
        .boxed()
    }
}

/// Das ganze Programm mit einer echten Datenbank, nur ohne Port und ohne Netz.
pub struct Machine {
    pub manager: Arc<Manager>,
    pub access: Arc<web::Access>,
    pub monitor: Arc<Monitor>,
    pub app: Router,
    file: PathBuf,
}

impl Machine {
    /// Startet in derselben Reihenfolge wie `main`.
    pub async fn open(file: &Path, connector: Arc<dyn Connector>) -> Self {
        let manager = Manager::with_retry(connector, Duration::from_millis(20));
        manager.restore(file.to_path_buf()).await.unwrap();
        // Sonst fragte jedes neue Passwort einen fremden Dienst nach Datenlecks.
        execute(file, "UPDATE policy SET leaked = 0");
        let access = web::Access::new(Auth::open(file).unwrap(), None).unwrap();
        let bots = manager.list().into_iter().map(|bot| bot.id).collect();
        access.auth.keep_bots(bots).await.unwrap();
        let _ = access.metrics.set(Metrics::open(file).unwrap());
        let bots = Bots::from(manager.clone());
        let monitor = Monitor::open(file, bots, uptime::discord(), None).unwrap();
        let app = web::router(manager.clone(), access.clone(), monitor.clone());
        Self {
            manager,
            access,
            monitor,
            app,
            file: file.to_path_buf(),
        }
    }

    /// Beendet es wie `main`: Bots trennen, alles speichern, Verbindungen schliessen.
    pub async fn close(self) {
        Bots::from(self.manager.clone()).close().await;
        state::settle(&self.file).unwrap();
    }
}

pub fn request(method: Method, path: &str, cookie: &str, body: Option<Value>) -> Request<Body> {
    let builder = Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, "127.0.0.1:9090")
        .header(header::COOKIE, cookie);
    match body {
        Some(body) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string())),
        None => builder.body(Body::empty()),
    }
    .unwrap()
}

/// Eine Anfrage von dem Geraet mit diesem Cookie. Ein Token steht nie in der Antwort.
pub async fn ask(
    app: &Router,
    cookie: &str,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let res = app.clone().oneshot(request(method, path, cookie, body));
    let res = res.await.unwrap();
    let status = res.status();
    let body = to_bytes(res.into_body(), 1 << 26).await.unwrap();
    let text = String::from_utf8_lossy(&body);
    assert!(!text.contains("GEHEIM"), "Token in der Antwort auf {path}");
    (status, serde_json::from_slice(&body).unwrap_or_default())
}

/// Meldet sich ueber diese Route an und liefert das Cookie.
pub async fn enter(app: &Router, path: &str, body: Value) -> String {
    let req = request(Method::POST, path, "", Some(body));
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::NO_CONTENT, "{path}");
    let cookie = res.headers()[header::SET_COOKIE].to_str().unwrap();
    cookie.split("; ").next().unwrap().to_owned()
}

pub async fn set_up(app: &Router, name: &str) -> String {
    enter(
        app,
        "/api/setup",
        json!({"name": name, "password": PASSWORD}),
    )
    .await
}

pub async fn sign_in(app: &Router, name: &str) -> String {
    enter(
        app,
        "/api/login",
        json!({"name": name, "password": PASSWORD}),
    )
    .await
}

/// Laedt Leute mit einem gemeinsamen Link ein und meldet sie an, einen nach dem anderen.
pub async fn invite(app: &Router, admin: &str, groups: &[String], names: &[String]) -> Vec<String> {
    let body = json!({"admin": false, "bots": 0, "groups": groups, "uses": names.len()});
    let (status, made) = ask(app, admin, Method::POST, "/api/invites", Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{made}");
    let link = made["link"].as_str().unwrap();
    let token = link.split_once("#invite=").unwrap().1;
    let mut cookies = vec![];
    for name in names {
        let body = json!({"token": token, "name": name, "password": PASSWORD});
        cookies.push(enter(app, "/api/join", body).await);
    }
    cookies
}

/// Gueltig aufgebaut, gehoert aber niemandem.
pub fn token(n: usize) -> String {
    format!("TESTTESTTESTTESTTESTTEST.GEHEIM.{n:030}")
}

/// Wartet grosszuegig, weil ausgelastete Rechner lange brauchen.
pub async fn until(what: &str, done: impl Fn() -> bool) {
    for _ in 0..1200 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{what} dauert zu lange");
}

pub fn online(manager: &Manager) -> usize {
    let all = manager.list();
    all.iter().filter(|b| b.status == Status::Online).count()
}
