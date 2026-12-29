//! Verlauf der Einstellungen, Vorschau und Änderungen an mehreren Bots.

use std::{path::PathBuf, sync::Arc, time::Duration};

use axum::{
    body::{to_bytes, Body},
    http::{header, Method, Request, StatusCode},
    Router,
};
use bot_manager::{
    auth::Auth,
    fleet::{Bots, Fleet},
    manager::{Connector, Exit, Manager, Session, Status},
    uptime::{self, Monitor},
    web,
};
use futures::{future::BoxFuture, FutureExt};
use serde_json::{json, Value};
use tower::ServiceExt;

const PASSWORD: &str = "nur für die Tests";

/// Verbindet sofort und bleibt, bis jemand stoppt.
struct Fake;

impl Connector for Fake {
    fn run(&self, s: Session) -> BoxFuture<'static, Exit> {
        async move {
            s.update(|l| {
                l.guilds_ready((0, 1), [(5, Some("Testserver".to_owned()))]);
                l.status = Status::Online;
            });
            s.cancelled().await;
            Exit::Retry("Gestoppt".into())
        }
        .boxed()
    }
}

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("discord-bmi-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    fn db(&self) -> PathBuf {
        self.0.join("discord-bmi.db")
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

async fn send(
    app: &Router,
    cookie: &str,
    method: Method,
    path: &str,
    body: Value,
) -> (StatusCode, Option<String>, Value) {
    let req = Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, "127.0.0.1:9090")
        .header(header::COOKIE, cookie);
    let req = match body {
        Value::Null => req.body(Body::empty()),
        body => req
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string())),
    };
    let res = app.clone().oneshot(req.unwrap()).await.unwrap();
    let status = res.status();
    let cookie = res.headers().get(header::SET_COOKIE);
    let cookie = cookie.map(|c| c.to_str().unwrap().split(';').next().unwrap().to_owned());
    let body = to_bytes(res.into_body(), 1 << 20).await.unwrap();
    let text = String::from_utf8(body.to_vec()).unwrap();
    assert!(!text.contains("GEHEIM"), "Geheimnis in der Antwort: {text}");
    (
        status,
        cookie,
        serde_json::from_str(&text).unwrap_or(Value::Null),
    )
}

struct Site {
    app: Router,
    chef: String,
}

impl Site {
    async fn new(bots: impl Into<Bots>, auth: Auth) -> Self {
        let bots = bots.into();
        let monitor = Monitor::in_memory(bots.clone(), uptime::discord());
        let app = web::router(bots, web::Access::new(auth, None).unwrap(), monitor);
        let login = json!({"name": "Chef", "password": PASSWORD});
        let (_, chef, _) = send(&app, "", Method::POST, "/api/setup", login).await;
        let chef = chef.expect("angemeldet");
        Self { app, chef }
    }

    async fn ask(&self, method: Method, path: &str, body: Value) -> (StatusCode, Value) {
        let (status, _, body) = send(&self.app, &self.chef, method, path, body).await;
        (status, body)
    }

    async fn bot(&self, name: &str, modules: &[&str]) -> String {
        let body = json!({"name": name, "modules": modules, "rules": "alt"});
        let (status, v) = self.ask(Method::POST, "/api/bots", body).await;
        assert_eq!(status, StatusCode::CREATED, "{v}");
        v["id"].as_str().unwrap().to_owned()
    }

    async fn anna(&self) -> String {
        let body = json!({"admin": false, "bots": 0});
        let (_, v) = self.ask(Method::POST, "/api/invites", body).await;
        let token = v["link"].as_str().unwrap().split_once("#invite=").unwrap();
        let body = json!({"token": token.1, "name": "Anna", "password": "noch ein langer Satz"});
        let (_, cookie, _) = send(&self.app, "", Method::POST, "/api/join", body).await;
        cookie.expect("angemeldet")
    }

    async fn history(&self, id: &str) -> Vec<Value> {
        let path = format!("/api/bots/{id}/configs");
        let (status, v) = self.ask(Method::GET, &path, Value::Null).await;
        assert_eq!(status, StatusCode::OK, "{v}");
        v["revisions"].as_array().unwrap().clone()
    }

    async fn preview(&self, bots: &[&str], change: &Value) -> Vec<Value> {
        let body = json!({"bots": bots, "change": change});
        let (status, v) = self.ask(Method::POST, "/api/configs/preview", body).await;
        assert_eq!(status, StatusCode::OK, "{v}");
        v["bots"].as_array().unwrap().clone()
    }

    async fn apply(&self, rows: &[Value], change: &Value, why: &str) -> Vec<Value> {
        // Abgelehnte haben in der Vorschau keine Prüfsumme.
        let tag = |r: &Value| r["tag"].as_str().unwrap_or("").to_owned();
        let bots = rows.iter().map(|r| json!({"id": r["id"], "tag": tag(r)}));
        let bots: Vec<_> = bots.collect();
        let body = json!({"bots": bots, "change": change, "why": why});
        let (status, v) = self.ask(Method::POST, "/api/configs/apply", body).await;
        assert_eq!(status, StatusCode::OK, "{v}");
        v["results"].as_array().unwrap().clone()
    }
}

fn states(rows: &[Value]) -> Vec<&str> {
    rows.iter().map(|r| r["state"].as_str().unwrap()).collect()
}

fn site() -> (Arc<Manager>, Auth) {
    let retry = Duration::from_millis(20);
    (
        Manager::with_retry(Arc::new(Fake), retry),
        Auth::in_memory(),
    )
}

#[tokio::test]
async fn every_change_is_kept_and_can_be_brought_back() {
    let (manager, auth) = site();
    let site = Site::new(manager, auth).await;
    let id = site.bot("Nova", &["ping"]).await;
    let path = format!("/api/bots/{id}");
    let new = json!({"name": "Luna", "modules": ["music"], "rules": "neu"});
    for _ in 0..2 {
        let (status, _) = site.ask(Method::PUT, &path, new.clone()).await;
        assert_eq!(status, StatusCode::OK);
    }
    // Was nicht dazugehört, erzeugt keine Fassung.
    let key = json!({"key": "sk-ant-GEHEIMGEHEIMGEHEIMGEHEIM"});
    site.ask(Method::PUT, &format!("{path}/ai-key"), key).await;
    let all = site.history(&id).await;
    assert_eq!(all.len(), 2, "{all:?}");
    assert_eq!(
        (&all[0]["why"], &all[1]["why"]),
        (&json!("edit"), &json!("new"))
    );
    assert_eq!(
        (&all[0]["name"], &all[1]["name"]),
        (&json!("Luna"), &json!("Nova"))
    );
    let mut keys: Vec<_> = all[0].as_object().unwrap().keys().collect();
    keys.sort();
    assert_eq!(keys, ["at", "modules", "name", "number", "rules", "why"]);

    let old =
        json!({"name": all[1]["name"], "modules": all[1]["modules"], "rules": all[1]["rules"]});
    let rows = site.preview(&[&id], &old).await;
    assert_eq!(rows[0]["before"]["name"], "Luna");
    assert_eq!(rows[0]["after"], old);
    assert_eq!(
        site.history(&id).await.len(),
        2,
        "die Vorschau schreibt nichts"
    );
    let done = site.apply(&rows, &old, "restore").await;
    assert_eq!(states(&done), ["done"]);
    let all = site.history(&id).await;
    assert_eq!((all.len(), &all[0]["why"]), (3, &json!("restore")));
    let (_, bots) = site.ask(Method::GET, "/api/bots", Value::Null).await;
    assert_eq!(
        (&bots[0]["name"], &bots[0]["rules"]),
        (&json!("Nova"), &json!("alt"))
    );
    assert_eq!(bots[0]["has_ai_key"], true, "Schlüssel bleiben");
    let (_, log) = site.ask(Method::GET, "/api/history", Value::Null).await;
    assert!(log
        .to_string()
        .contains("Frühere Einstellungen wiederhergestellt"));

    let (status, _) = site.ask(Method::DELETE, &path, Value::Null).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = site
        .ask(Method::GET, &format!("{path}/configs"), Value::Null)
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn several_bots_change_together_and_conflicts_stay_visible() {
    let (manager, auth) = site();
    let site = Site::new(manager.clone(), auth).await;
    let token = format!("TESTTESTTESTTESTTESTTEST.GEHEIM.{:030}", 1);
    let live =
        json!({"name": "Live", "token": token, "modules": ["ping", "music"], "rules": "alt"});
    let (_, v) = site.ask(Method::POST, "/api/bots", live).await;
    let live = v["id"].as_str().unwrap().to_owned();
    manager.start(&live).await.unwrap();
    while manager.list()[0].status != Status::Online {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let calm = site.bot("Ruhig", &["ping"]).await;
    let same = site.bot("Fertig", &["poll"]).await;
    let late = site.bot("Spät", &["ping"]).await;

    let change = json!({"add": ["poll"], "remove": ["music"]});
    let rows = site
        .preview(&[&live, &calm, &same, &late, "gibt-es-nicht"], &change)
        .await;
    assert_eq!(
        states(&rows),
        ["ready", "ready", "same", "ready", "missing"]
    );
    assert_eq!(rows[0]["servers"][0]["name"], "Testserver");
    assert_eq!(
        (&rows[0]["reconnect"], &rows[1]["reconnect"]),
        (&json!(true), &json!(false))
    );
    assert_eq!(rows[0]["after"]["modules"], json!(["ping", "poll"]));

    // Zwischen Vorschau und Bestätigung ändert jemand anderes einen der Bots.
    let other = json!({"name": "Spät", "modules": [], "rules": "anders"});
    site.ask(Method::PUT, &format!("/api/bots/{late}"), other)
        .await;
    let results = site.apply(&rows, &change, "shared").await;
    assert_eq!(
        states(&results),
        ["done", "done", "same", "conflict", "missing"]
    );
    assert_eq!(results[0]["reconnect"], true);
    let find = |id: &str| manager.list().into_iter().find(|b| b.id == id).unwrap();
    assert_eq!(find(&live).modules, ["ping", "poll"]);
    assert_eq!(find(&live).rules, "alt");
    assert_eq!(
        (find(&late).modules.len(), find(&late).rules),
        (0, "anders".to_owned())
    );
    // Dieselbe Bestätigung gilt nicht zweimal und nicht für etwas anderes.
    assert_eq!(
        states(&site.apply(&rows[..1], &change, "shared").await),
        ["conflict"]
    );
    let rows = site.preview(&[&calm], &json!({"rules": "a"})).await;
    let results = site.apply(&rows, &json!({"rules": "b"}), "copy").await;
    assert_eq!(states(&results), ["conflict"]);
    manager.stop_all().await;
}

#[tokio::test]
async fn only_bots_one_may_edit_are_touched() {
    let (manager, auth) = site();
    let mut site = Site::new(manager.clone(), auth).await;
    let anna = site.anna().await;
    let mut ids = vec![];
    for (name, level) in [
        ("Fremd", None),
        ("Sehen", Some("view")),
        ("Ändern", Some("edit")),
    ] {
        let id = site.bot(name, &["ping"]).await;
        if let Some(level) = level {
            let body = json!({"name": "Anna", "level": level});
            let (status, v) = site
                .ask(Method::PUT, &format!("/api/bots/{id}/rights"), body)
                .await;
            assert_eq!(status, StatusCode::OK, "{v}");
        }
        ids.push(id);
    }
    let all: Vec<&str> = ids.iter().map(String::as_str).collect();
    let change = json!({"rules": "neu"});
    let as_chef = site.preview(&all, &change).await;
    let chef = std::mem::replace(&mut site.chef, anna);
    let rows = site.preview(&all, &change).await;
    assert_eq!(states(&rows), ["missing", "forbidden", "ready"]);
    assert!(
        rows[0].get("name").is_none() && rows[1].get("before").is_none(),
        "{rows:?}"
    );
    // Auch mit den richtigen Prüfsummen eines anderen Kontos.
    let results = site.apply(&as_chef, &change, "shared").await;
    assert_eq!(states(&results), ["missing", "forbidden", "done"]);
    for (id, status) in all.iter().zip([404, 403, 200]) {
        let path = format!("/api/bots/{id}/configs");
        assert_eq!(
            site.ask(Method::GET, &path, Value::Null).await.0,
            status,
            "{id}"
        );
    }
    site.chef = chef;
    let rules: Vec<_> = manager.list().into_iter().map(|b| b.rules).collect();
    assert_eq!(rules, ["alt", "alt", "neu"]);

    let (id, tag) = (all[0], "x");
    let ok = json!({"id": id, "tag": tag});
    let many: Vec<_> = (0..101).map(|n| n.to_string()).collect();
    for (path, body, expected) in [
        ("preview", json!({"bots": [], "change": change}), 400),
        ("preview", json!({"bots": [id, id], "change": change}), 400),
        ("preview", json!({"bots": many, "change": change}), 400),
        ("preview", json!({"bots": [id], "change": {}}), 400),
        (
            "preview",
            json!({"bots": [id], "change": {"add": ["x"]}}),
            400,
        ),
        (
            "preview",
            json!({"bots": [id], "change": {"token": "x"}}),
            422,
        ),
        (
            "apply",
            json!({"bots": [ok], "change": change, "why": "edit"}),
            400,
        ),
        (
            "apply",
            json!({"bots": [{"id": id}], "change": change, "why": "copy"}),
            422,
        ),
    ] {
        let path = format!("/api/configs/{path}");
        let (status, v) = site.ask(Method::POST, &path, body.clone()).await;
        assert_eq!(status, expected, "{body}: {v}");
        let (status, ..) = send(&site.app, "", Method::POST, &path, body).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
}

#[tokio::test]
async fn the_history_survives_a_restart_and_ends_with_the_bot() {
    let folder = Folder::new();
    let count = |id: &str| -> i64 {
        let db = rusqlite::Connection::open(folder.db()).unwrap();
        let query = "SELECT count(*) FROM configs WHERE bot = ?1";
        db.query_row(query, [id], |r| r.get(0)).unwrap()
    };
    let start = || async {
        let (manager, auth) = site();
        manager.restore(folder.db()).await.unwrap();
        (Site::new(manager.clone(), auth).await, manager)
    };
    let (site, manager) = start().await;
    let id = site.bot("Nova", &[]).await;
    for n in 0..35 {
        let body = json!({"name": "Nova", "modules": [], "rules": format!("Fassung {n}")});
        site.ask(Method::PUT, &format!("/api/bots/{id}"), body)
            .await;
    }
    assert_eq!(count(&id), 30, "die ältesten sind weg");
    let before = site.history(&id).await;
    drop((site, manager));

    let (site, manager) = start().await;
    assert_eq!(site.history(&id).await, before);
    assert_eq!((before.len(), &before[0]["number"]), (30, &json!(36)));
    drop((site, manager));
    // Ein Bot aus der Zeit vor dem Verlauf beginnt mit dem Stand, den er hat.
    let db = rusqlite::Connection::open(folder.db()).unwrap();
    db.execute_batch("DELETE FROM configs").unwrap();
    drop(db);
    let (site, _) = start().await;
    let all = site.history(&id).await;
    assert_eq!((all.len(), &all[0]["why"]), (1, &json!("found")));
    assert_eq!(all[0]["rules"], "Fassung 34");
    site.ask(Method::DELETE, &format!("/api/bots/{id}"), Value::Null)
        .await;
    assert_eq!(count(&id), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn it_works_across_processes() {
    let folder = Folder::new();
    let start = || {
        let program = env!("CARGO_BIN_EXE_bot-manager").into();
        // Niemand verbindet sich, die Adresse bleibt unbenutzt.
        let nowhere = Some("http://127.0.0.1:9".to_owned());
        Fleet::start(folder.db(), 2, program, nowhere)
    };
    let fleet = start().await.unwrap();
    let site = Site::new(fleet.clone(), Auth::in_memory()).await;
    let mut ids = vec![];
    for name in ["Eins", "Zwei", "Drei"] {
        ids.push(site.bot(name, &["ping"]).await);
    }
    let all: Vec<&str> = ids.iter().map(String::as_str).collect();
    let change = json!({"modules": ["poll"], "rules": "gemeinsam"});
    let rows = site.preview(&all, &change).await;
    let other = json!({"name": "Drei", "modules": [], "rules": ""});
    site.ask(Method::PUT, &format!("/api/bots/{}", all[2]), other)
        .await;
    let results = site.apply(&rows, &change, "copy").await;
    assert_eq!(states(&results), ["done", "done", "conflict"]);
    fleet.close().await;

    let fleet = start().await.unwrap();
    let site = Site::new(fleet.clone(), Auth::in_memory()).await;
    for (id, why) in all.iter().zip(["copy", "copy", "edit"]) {
        let found = site.history(id).await;
        assert_eq!((found.len(), &found[0]["why"]), (2, &json!(why)));
    }
    fleet.close().await;
}
