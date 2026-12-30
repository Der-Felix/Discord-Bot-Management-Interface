//! Das Systemcenter: Wer es sehen darf und dass der Bericht niemanden verrät.

use std::sync::Arc;

use axum::{
    body::{to_bytes, Body},
    http::{header, Method, Request, StatusCode},
    Router,
};
use bot_manager::{
    auth::Auth,
    discord::DiscordConnector,
    manager::Manager,
    uptime::{self, Monitor},
    web,
};
use serde_json::{json, Value};
use tower::ServiceExt;

const PATHS: [(Method, &str); 3] = [
    (Method::GET, "/api/center"),
    (Method::POST, "/api/center"),
    (Method::GET, "/api/center/report"),
];

fn request(method: Method, path: &str, cookie: &str, body: Option<Value>) -> Request<Body> {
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

async fn ask(
    app: &Router,
    cookie: &str,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> (StatusCode, String) {
    let res = app.clone().oneshot(request(method, path, cookie, body));
    let res = res.await.unwrap();
    let status = res.status();
    let body = to_bytes(res.into_body(), 1 << 20).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

/// Meldet an und liefert das Cookie.
async fn enter(app: &Router, path: &str, body: Value) -> String {
    let req = request(Method::POST, path, "", Some(body));
    let res = app.clone().oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    let cookie = res.headers()[header::SET_COOKIE].to_str().unwrap();
    cookie.split("; ").next().unwrap().to_owned()
}

#[tokio::test]
async fn only_admins_see_the_center_and_the_report_stays_anonymous() {
    let manager = Manager::new(Arc::new(DiscordConnector::default()));
    let monitor = Monitor::in_memory(manager.clone(), uptime::discord());
    let access = web::Access::new(Auth::in_memory(), None).unwrap();
    let app = web::router(manager, access, monitor);

    let chief = json!({"name": "Chefin", "password": "ein langer Satz als Passwort"});
    let admin = enter(&app, "/api/setup", chief).await;
    let invite = Some(json!({"admin": false, "bots": 3}));
    let (_, text) = ask(&app, &admin, Method::POST, "/api/invites", invite).await;
    let link: Value = serde_json::from_str(&text).unwrap();
    let token = link["link"].as_str().unwrap().split_once("#invite=");
    let join =
        json!({"token": token.unwrap().1, "name": "Anna", "password": "noch ein langer Satz"});
    let anna = enter(&app, "/api/join", join).await;

    for (method, path) in PATHS {
        let (status, _) = ask(&app, "", method.clone(), path, None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {path}");
        let (status, text) = ask(&app, &anna, method.clone(), path, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {path}");
        assert!(!text.contains("database"), "{text}");
    }

    let body = json!({"name": "Nova vom Verein", "modules": ["ping", "ai"], "rules": "Seid nett"});
    let (status, text) = ask(&app, &admin, Method::POST, "/api/bots", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{text}");
    let bot: Value = serde_json::from_str(&text).unwrap();
    let id = bot["id"].as_str().unwrap();

    for method in [Method::GET, Method::POST] {
        let (status, text) = ask(&app, &admin, method, "/api/center", None).await;
        assert_eq!(status, StatusCode::OK, "{text}");
        let seen: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(seen["program"]["version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(
            (&seen["bots"]["all"], &seen["bots"]["drafts"]),
            (&json!(1), &json!(1))
        );
        let flaw = &seen["flaws"][0];
        assert_eq!(
            (&flaw["bot"], &flaw["code"]),
            (&json!(id), &json!("no-token"))
        );
        for part in ["tools", "storage", "backup"] {
            assert!(seen[part].is_object(), "{part}");
        }
    }

    let (status, text) = ask(&app, &admin, Method::GET, "/api/center/report", None).await;
    assert_eq!(status, StatusCode::OK, "{text}");
    for private in ["Nova", "Verein", "nett", "Chefin", "Anna", id] {
        assert!(!text.contains(private), "{private}: {text}");
    }
    let report: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(report["bots"][0]["problems"], json!(["no-token"]));
    assert_eq!(report["bots"][0]["modules"], json!(["ping", "ai"]));
    let checks = report["checks"].as_array().unwrap();
    assert!(checks
        .iter()
        .any(|c| c["check"] == "Zweiter Faktor" && c["state"] == "note"));
}
