use axum::{
    body::{to_bytes, Body},
    http::{Request, StatusCode},
};
use bot_manager::{discord::DiscordConnector, manager::Manager, web};
use std::sync::Arc;
use tower::ServiceExt;

#[tokio::test]
async fn dashboard_is_self_contained() {
    let app = web::router(Manager::new(Arc::new(DiscordConnector)));
    for (path, mime, signature) in [
        ("/", "text/html", "<!doctype html>"),
        ("/app.css", "text/css", "@font-face"),
        ("/app.js", "text/javascript", "/api/bots"),
        ("/theme.js", "text/javascript", "botdeck.theme"),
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
