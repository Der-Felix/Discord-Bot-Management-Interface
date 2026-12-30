use axum::{
    body::{to_bytes, Body},
    http::{Request, StatusCode},
};
use bot_manager::{
    auth::Auth,
    discord::DiscordConnector,
    manager::Manager,
    uptime::{self, Monitor},
    web,
};
use std::sync::Arc;
use tower::ServiceExt;

#[tokio::test]
async fn dashboard_is_self_contained() {
    let access = web::Access::new(Auth::in_memory(), None).unwrap();
    let manager = Manager::new(Arc::new(DiscordConnector::default()));
    let monitor = Monitor::in_memory(manager.clone(), uptime::discord());
    let app = web::router(manager, access, monitor);
    // Beim Anmelden muss jede eingebundene Datei auch ohne Sitzung verfügbar sein.
    let html = include_str!("../web/index.html");
    let mut scripts = std::collections::HashSet::new();
    for line in html.lines().map(str::trim) {
        let mime = if line.starts_with("<script ") {
            "text/javascript"
        } else if line.starts_with("<link rel=\"stylesheet\"") {
            "text/css"
        } else {
            continue;
        };
        let path = line.split('"').find(|s| s.starts_with('/')).expect(line);
        assert!(path.starts_with('/') && !path.starts_with("//"), "{path}");
        assert!(scripts.insert(path), "Doppelt eingebunden: {path}");
        let response = app
            .clone()
            .oneshot(
                Request::get(path)
                    .header("host", "127.0.0.1:9090")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        assert!(
            response.headers()["content-type"]
                .to_str()
                .unwrap()
                .starts_with(mime),
            "{path}"
        );
        let bytes = to_bytes(response.into_body(), 512 * 1024).await.unwrap();
        let current = std::fs::read(format!("web{path}")).unwrap();
        assert!(
            bytes.as_ref() == current.as_slice(),
            "Eingebettete Datei weicht ab: {path}"
        );
    }
    for (path, mime, signature) in [
        ("/", "text/html", "<!doctype html>"),
        ("/app.css", "text/css", "@font-face"),
        ("/app.js", "text/javascript", "/api/bots"),
        ("/account.js", "text/javascript", "/confirm/passkey"),
        ("/bot.js", "text/javascript", "renderBot"),
        ("/board.js", "text/javascript", "/tastes/boards"),
        ("/controls.js", "text/javascript", "openCalendar"),
        ("/map.js", "text/javascript", "renderMaps"),
        ("/actions.js", "text/javascript", "Aktionen"),
        ("/theme.js", "text/javascript", "bmi.theme"),
        ("/icon.svg", "image/svg+xml", "<svg"),
        ("/favicon.ico", "image/x-icon", "\0\0\x01\0"),
        ("/touch-icon.png", "image/png", "PNG"),
        (
            "/app.webmanifest",
            "application/manifest+json",
            "standalone",
        ),
        ("/app-192.png", "image/png", "PNG"),
        ("/app-512.png", "image/png", "PNG"),
        ("/app-mask.png", "image/png", "PNG"),
        ("/space-grotesk.woff2", "font/woff2", "wOF2"),
        ("/inter.woff2", "font/woff2", "wOF2"),
    ] {
        let response = app
            .clone()
            .oneshot(
                Request::get(path)
                    .header("host", "127.0.0.1:9090")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        assert!(response.headers()["content-type"]
            .to_str()
            .unwrap()
            .starts_with(mime));
        let bytes = to_bytes(response.into_body(), 512 * 1024).await.unwrap();
        assert!(
            bytes
                .windows(signature.len())
                .any(|s| s == signature.as_bytes()),
            "{path}"
        );
    }
}

/// Texte in Anführungszeichen aus einem Abschnitt von `web/app.js`.
fn quoted(start: &str) -> Vec<&'static str> {
    let js = include_str!("../web/app.js");
    let part = js.split_once(start).unwrap().1;
    let part = part.split_once("\n};").unwrap().0;
    part.split('"').skip(1).step_by(2).collect()
}

#[test]
fn guide_lists_every_module_and_only_existing_files() {
    let page = include_str!("../docs/index.html");
    let commands = quoted("const commands = {");
    let presets = quoted("const presets = {");
    assert_eq!((commands.len(), presets.len()), (35, 72));
    for text in commands.into_iter().chain(presets) {
        assert!(page.contains(&format!(">{text}<")), "fehlt: {text}");
    }

    let docs = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("docs");
    for start in ["src=\"", "href=\""] {
        for link in page.split(start).skip(1) {
            let link = link.split('"').next().unwrap();
            if let Some(id) = link.strip_prefix('#') {
                assert!(page.contains(&format!("id=\"{id}\"")), "{link}");
            } else if !link.starts_with("https://") {
                assert!(docs.join(link).is_file(), "{link}");
            }
        }
    }
}
