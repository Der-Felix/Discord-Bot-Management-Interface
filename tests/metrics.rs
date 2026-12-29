//! Messwerte über die Schnittstelle: Zähler aus einem Lauf, Rechte und Löschen.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    body::{to_bytes, Body},
    http::{Request, StatusCode},
    Router,
};
use bot_manager::{
    auth::Auth,
    manager::{Connector, Exit, Manager, Session, Status},
    metrics::Metrics,
    uptime::{self, Monitor},
    web,
};
use futures::{future::BoxFuture, FutureExt};
use serde_json::{json, Value};
use tower::ServiceExt;

const PASSWORD: &str = "nur dieser Test";

/// Merkt sich jeden Lauf, damit der Test darin Befehle zählen kann.
#[derive(Default)]
struct Fake(Arc<Mutex<Vec<Session>>>);

impl Connector for Fake {
    fn run(&self, session: Session) -> BoxFuture<'static, Exit> {
        self.0.lock().unwrap().push(session.clone());
        async move {
            session.update(|live| live.status = Status::Online);
            session.cancelled().await;
            Exit::Retry("beendet".into())
        }
        .boxed()
    }
}

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

async fn ask(app: &Router, who: &str, method: &str, path: &str, body: Value) -> (u16, Value) {
    let (status, _, body) = send(app, who, method, path, body).await;
    (status, body)
}

async fn send(
    app: &Router,
    who: &str,
    method: &str,
    path: &str,
    body: Value,
) -> (u16, String, Value) {
    let req = Request::builder().method(method).uri(path);
    let req = req.header("host", "127.0.0.1:9090").header("cookie", who);
    let req = req.header("content-type", "application/json");
    let req = req.body(match body {
        Value::Null => Body::empty(),
        body => Body::from(body.to_string()),
    });
    let res = app.clone().oneshot(req.unwrap()).await.unwrap();
    let status = res.status().as_u16();
    let cookie = res.headers().get("set-cookie");
    let cookie = cookie.map_or("", |c| c.to_str().unwrap());
    let cookie = cookie.split(';').next().unwrap_or_default().to_owned();
    let body = to_bytes(res.into_body(), 1 << 20).await.unwrap();
    let body = serde_json::from_slice(&body).unwrap_or_default();
    (status, cookie, body)
}

#[tokio::test(flavor = "multi_thread")]
async fn everyone_sees_only_the_numbers_of_their_bots() {
    let folder = std::env::temp_dir().join(format!("discord-bmi-zahlen-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let folder = Folder(folder);
    let file = folder.0.join("discord-bmi.db");
    let runs = Arc::default();
    let manager = Manager::new(Arc::new(Fake(Arc::clone(&runs))));
    manager.restore(file.clone()).await.unwrap();
    let auth = Auth::open(&file).unwrap();
    // Sonst fragt der Test draußen nach bekannten Datenlecks.
    let db = rusqlite::Connection::open(&file).unwrap();
    db.execute("UPDATE policy SET leaked = 0", []).unwrap();
    let access = web::Access::new(auth, None).unwrap();
    let monitor = Monitor::open(&file, manager.clone(), uptime::discord(), None).unwrap();
    let app = web::router(manager.clone(), access.clone(), monitor);

    let login = json!({"name": "Chef", "password": PASSWORD});
    let (_, admin, _) = send(&app, "", "POST", "/api/setup", login).await;
    let day = "/api/metrics/24h";
    let (status, _) = ask(&app, &admin, "GET", day, json!(null)).await;
    assert_eq!(status, 503, "ohne Datenbank");
    assert!(access.metrics.set(Metrics::open(&file).unwrap()).is_ok());

    let invite = json!({"admin": false, "bots": 0});
    let (_, v) = ask(&app, &admin, "POST", "/api/invites", invite).await;
    let token = v["link"]
        .as_str()
        .unwrap()
        .split_once("#invite=")
        .unwrap()
        .1;
    let join = json!({"token": token, "name": "Anna", "password": PASSWORD});
    let (_, anna, _) = send(&app, "", "POST", "/api/join", join).await;

    let mut ids = vec![];
    for n in 0..2 {
        let token = format!("TESTTESTTESTTESTTESTTEST.GEHEIM.{n:030}");
        let new = json!({"name": format!("Bot {n}"), "token": token, "modules": ["ping"]});
        let (_, v) = ask(&app, &admin, "POST", "/api/bots", new).await;
        let id = v["id"].as_str().unwrap().to_owned();
        let start = format!("/api/bots/{id}/start");
        assert_eq!(ask(&app, &admin, "POST", &start, json!(null)).await.0, 200);
        ids.push(id);
    }
    let sessions: Vec<Session> = loop {
        let all: Vec<Session> = runs.lock().unwrap().clone();
        if all.len() == 2 {
            break all;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    for session in &sessions {
        let took = Duration::from_millis(20);
        session.bot.usage.command(Some("/ping"), took, false);
        session.bot.usage.command(None, took, true);
    }
    manager.save_metrics().await;

    let one = |id: &str| format!("/api/bots/{id}/metrics/24h");
    let (status, v) = ask(&app, &admin, "GET", day, json!(null)).await;
    assert_eq!(status, 200);
    assert_eq!(
        (&v["totals"]["commands"], &v["hidden"]),
        (&json!(4), &json!(false))
    );
    assert_eq!(v["bots"].as_array().unwrap().len(), 2);
    assert_eq!(
        v["top"][0],
        json!({"name": "/ping", "uses": 2, "failed": 0, "took": 20})
    );
    assert_eq!(v["top"][1]["name"], "own");
    assert_eq!(v["commands"].as_array().unwrap().len(), 144);
    assert!(v["server"]["cpu"].is_array());
    for (path, wanted) in [
        ("/api/metrics/1y".to_owned(), 404),
        ("/api/metrics/".into(), 404),
        ("/api/bots/fehlt/metrics/24h".into(), 404),
        (format!("/api/bots/{}/metrics/x", ids[0]), 404),
        (one(&ids[0]), 200),
    ] {
        let (status, _) = ask(&app, &admin, "GET", &path, json!(null)).await;
        assert_eq!(status, wanted, "{path}");
        let (status, _) = ask(&app, "", "GET", &path, json!(null)).await;
        assert_eq!(status, 401, "ohne Anmeldung: {path}");
    }
    let (status, _) = ask(&app, &admin, "POST", day, json!({})).await;
    assert_eq!(status, 405);

    // Ohne Recht sieht Anna nichts, nicht einmal, dass es Bots gibt.
    let (status, v) = ask(&app, &anna, "GET", day, json!(null)).await;
    assert_eq!((status, &v["totals"]["commands"]), (200, &json!(0)));
    assert!(v["bots"].as_array().unwrap().is_empty() && v["top"].as_array().unwrap().is_empty());
    assert_eq!(v["server"], json!(null));
    assert!(ids.iter().all(|id| !v.to_string().contains(id.as_str())));
    assert_eq!(
        ask(&app, &anna, "GET", &one(&ids[0]), json!(null)).await.0,
        404
    );
    // Ansehen zeigt Zahlen, aber wie beim Protokoll keine Namen von Befehlen.
    for (level, names) in [("view", 0), ("edit", 2)] {
        let share = json!({"name": "Anna", "level": level});
        let path = format!("/api/bots/{}/rights", ids[0]);
        assert_eq!(ask(&app, &admin, "PUT", &path, share).await.0, 200);
        for path in [day.to_owned(), one(&ids[0])] {
            let (status, v) = ask(&app, &anna, "GET", &path, json!(null)).await;
            assert_eq!(
                (status, &v["totals"]["commands"]),
                (200, &json!(2)),
                "{level}"
            );
            assert_eq!(v["top"].as_array().unwrap().len(), names, "{level} {path}");
            assert_eq!(v["hidden"], json!(names == 0));
            assert!(!v.to_string().contains(&ids[1]) && !v.to_string().contains("Bot 1"));
        }
        assert_eq!(
            ask(&app, &anna, "GET", &one(&ids[1]), json!(null)).await.0,
            404
        );
    }
    // Die Auslastung sehen alle erst, wenn ein Admin es erlaubt.
    db.execute("UPDATE policy SET load = 1", []).unwrap();
    let (_, v) = ask(&app, &anna, "GET", day, json!(null)).await;
    assert!(v["server"].is_object());

    // Mit dem Bot verschwinden seine Zahlen von der Platte.
    let rows = |id: &str| -> i64 {
        let query = "SELECT count(*) FROM metric_commands WHERE bot = ?1";
        db.query_row(query, [id], |r| r.get(0)).unwrap()
    };
    assert_eq!(rows(&ids[0]), 6);
    let path = format!("/api/bots/{}", ids[0]);
    assert_eq!(ask(&app, &admin, "DELETE", &path, json!(null)).await.0, 204);
    sessions[0]
        .bot
        .usage
        .command(Some("/ping"), Duration::ZERO, false);
    manager.save_metrics().await;
    assert_eq!((rows(&ids[0]), rows(&ids[1])), (0, 6));

    // Die Dateien der Oberfläche brauchen keine Anmeldung.
    for path in ["/metrics.js", "/metrics.css"] {
        let req = Request::get(path).header("host", "127.0.0.1:9090");
        let res = app.clone().oneshot(req.body(Body::empty()).unwrap()).await;
        assert_eq!(res.unwrap().status(), StatusCode::OK, "{path}");
    }
    manager.stop_all().await;
}
