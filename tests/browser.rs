//! Echter Browser gegen das Dashboard mit flüchtigem Testkonto und leerem Botbestand.
//! BMI_BROWSER auf Edge oder Chromium setzen, dann cargo test --test browser -- --ignored.
use base64::{engine::general_purpose::STANDARD, Engine};
use bot_manager::{auth::Auth, discord::DiscordConnector, manager::Manager, uptime, web};
use futures::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::{path::PathBuf, process::Stdio, sync::Arc, time::Duration};
use tokio::{
    net::TcpListener,
    process::Command,
    time::{sleep, timeout},
};
use tokio_tungstenite::{connect_async, tungstenite::Message};

struct Profile(PathBuf);
impl Drop for Profile {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[tokio::test]
#[ignore = "Braucht einen Chromium-Browser"]
async fn dashboard_in_browser() {
    let binary = std::env::var_os("BMI_BROWSER").expect("BMI_BROWSER fehlt");
    // Auch beim Test des verschlüsselten Uploads nur im eigenen Testordner schreiben.
    let path = std::env::temp_dir().join(format!("bmi-browser-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&path).unwrap();
    let profile = Profile(path);
    std::env::set_var("DISCORD_BMI_MUSIC_DIR", profile.0.join("music"));
    std::env::set_var("DISCORD_BMI_STATE", profile.0.join("test.db"));
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("Testport belegt");
    let access = web::Access::new(Auth::in_memory(), None).unwrap();
    let manager = Manager::new(Arc::new(DiscordConnector::default()));
    let monitor = uptime::Monitor::in_memory(manager.clone(), uptime::discord());
    // Nur im Test den zufällig zugewiesenen Port auf den lokalen Standardport abbilden.
    let addr = listener.local_addr().unwrap();
    let app = web::router(manager, access, monitor).layer(axum::middleware::map_request(
        move |mut req: axum::extract::Request| async move {
            use axum::http::header::{HOST, ORIGIN};
            let headers = req.headers_mut();
            if headers.get(HOST).is_some_and(|h| *h == addr.to_string()) {
                headers.insert(HOST, "127.0.0.1:9090".parse().unwrap());
            }
            if headers
                .get(ORIGIN)
                .is_some_and(|h| *h == format!("http://{addr}"))
            {
                headers.insert(ORIGIN, "http://127.0.0.1:9090".parse().unwrap());
            }
            req
        },
    ));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let edge = profile.0.join("edge");
    let mut child = Command::new(binary)
        .args([
            "--headless=new",
            "--disable-background-networking",
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-sync",
            "--remote-debugging-port=0",
        ])
        .arg(format!("--user-data-dir={}", edge.display()))
        .arg("about:blank")
        .stderr(Stdio::null())
        .stdout(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();

    timeout(Duration::from_secs(90), async {
        let http = reqwest::Client::builder().no_proxy().build().unwrap();
        let target = loop {
            assert!(
                child.try_wait().unwrap().is_none(),
                "Browser vorzeitig beendet"
            );
            sleep(Duration::from_millis(100)).await;
            let Ok(port) = std::fs::read_to_string(edge.join("DevToolsActivePort")) else {
                continue;
            };
            let Some(port) = port.lines().next().and_then(|s| s.parse::<u16>().ok()) else {
                continue;
            };
            let Ok(response) = http
                .get(format!("http://127.0.0.1:{port}/json/list"))
                .send()
                .await
            else {
                continue;
            };
            let pages: Value = serde_json::from_slice(&response.bytes().await.unwrap()).unwrap();
            if let Some(page) = pages
                .as_array()
                .unwrap()
                .iter()
                .find(|p| p["type"] == "page" && p["url"] == "about:blank")
            {
                break page["webSocketDebuggerUrl"].as_str().unwrap().to_string();
            }
        };
        let (socket, _) = connect_async(target).await.unwrap();
        let mut page = Page { socket, id: 0 };
        page.call("Runtime.enable", json!({})).await;
        page.call("Page.enable", json!({})).await;
        for (width, height) in [(390, 844), (820, 1024), (1440, 900)] {
            page.call(
                "Emulation.setDeviceMetricsOverride",
                json!({
                    "width":width,"height":height,"deviceScaleFactor":1,"mobile":width<1000
                }),
            )
            .await;
            if width == 390 {
                page.call("Page.navigate", json!({"url":format!("http://{addr}/")}))
                    .await;
                page.loaded().await;
            }
            eprintln!("{width} × {height}");
            page.step("login", width).await;
            let shot = page
                .call("Page.captureScreenshot", json!({"format":"png"}))
                .await;
            std::fs::create_dir_all("target/browser").unwrap();
            std::fs::write(
                format!("target/browser/{width}.png"),
                STANDARD.decode(shot["data"].as_str().unwrap()).unwrap(),
            )
            .unwrap();
            page.step("navigation", width).await;
            if width == 390 {
                page.step("export", width).await;
            }
            page.step("logout", width).await;
            page.loaded().await;
            page.step("verify", width).await;
        }
        page.send("Browser.close", json!({})).await;
        child.wait().await.unwrap();
    })
    .await
    .expect("Zeitlimit für Browser-Test");
}

// DevTools spricht nur mit der leeren Testinstanz dieses Prozesses.
struct Page {
    socket: tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
    id: u32,
}

impl Page {
    async fn send(&mut self, method: &str, params: Value) {
        self.id += 1;
        let msg = json!({"id":self.id,"method":method,"params":params});
        self.socket
            .send(Message::Text(msg.to_string()))
            .await
            .unwrap();
    }

    async fn next(&mut self) -> Value {
        loop {
            let msg = self.socket.next().await.unwrap().unwrap();
            if !msg.is_text() {
                continue;
            }
            let data: Value = serde_json::from_str(msg.to_text().unwrap()).unwrap();
            assert_ne!(
                data["method"], "Runtime.exceptionThrown",
                "{}",
                data["params"]["exceptionDetails"]
            );
            return data;
        }
    }

    async fn loaded(&mut self) {
        while self.next().await["method"] != "Page.loadEventFired" {}
    }

    async fn call(&mut self, method: &str, params: Value) -> Value {
        self.send(method, params).await;
        loop {
            let mut data = self.next().await;
            if data["id"] == self.id {
                assert!(data["error"].is_null(), "{}", data["error"]);
                let result = data["result"].take();
                assert!(
                    result["exceptionDetails"].is_null(),
                    "{}",
                    result["exceptionDetails"]
                );
                return result;
            }
        }
    }

    async fn step(&mut self, step: &str, width: u32) {
        let expression = format!(
            "({})('{step}',{width},'{}')",
            include_str!("browser.js"),
            env!("CARGO_PKG_VERSION")
        );
        let response = self
            .call(
                "Runtime.evaluate",
                json!({"expression":expression,"awaitPromise":true,"returnByValue":true}),
            )
            .await;
        assert_eq!(response["result"]["value"], true, "{step}");
    }
}
