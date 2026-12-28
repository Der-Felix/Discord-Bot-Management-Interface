//! Der eigene Zugang über HTTPS mit echten Verbindungen auf diesem Gerät.

use std::{sync::Arc, time::Duration};

use axum::{
    body::{to_bytes, Body},
    http::{header, Method, Request, StatusCode},
    response::IntoResponse,
    Router,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use bot_manager::{
    auth::Auth,
    door::{Door, Given},
    manager::{Connector, Exit, Manager, Session},
    uptime::{self, Monitor},
    web::{self, Access},
};
use futures::{future::BoxFuture, FutureExt};
use rcgen::{BasicConstraints, CertificateParams, CertifiedIssuer, IsCa, KeyPair};
use rustls::{pki_types::ServerName, ClientConfig, RootCertStore};
use serde_json::{json, Value};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    time::timeout,
};
use tokio_rustls::TlsConnector;
use tower::ServiceExt;

const HOME: &str = "bots.example.org";
const STATUS: &str = "status.example.org";

struct Nobody;

impl Connector for Nobody {
    fn run(&self, s: Session) -> BoxFuture<'static, Exit> {
        async move {
            s.cancelled().await;
            Exit::Retry("Gestoppt".into())
        }
        .boxed()
    }
}

struct World {
    app: Router,
    page: Router,
    access: Arc<Access>,
    monitor: Arc<Monitor>,
    admin: String,
    issuer: CertifiedIssuer<'static, KeyPair>,
    port: u16,
}

fn free_port() -> u16 {
    let socket = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    socket.local_addr().unwrap().port()
}

fn pem(kind: &str, der: &[u8]) -> String {
    let text = STANDARD.encode(der);
    format!("-----BEGIN {kind}-----\n{text}\n-----END {kind}-----\n")
}

impl World {
    async fn new() -> Self {
        let manager = Manager::new(Arc::new(Nobody));
        let monitor = Monitor::in_memory(manager.clone(), uptime::discord());
        let access = Access::new(Auth::in_memory(), None).unwrap();
        let app = web::router(manager, access.clone(), monitor.clone());
        let page = web::status_page(monitor.clone(), access.clone());
        let door = Door::new(&access, monitor.clone(), inside());
        let _ = access.door.set(door.clone());
        door.start(app.clone(), page.clone()).await;

        let login = json!({"name": "Chef", "password": "nur für diesen Test"}).to_string();
        let req = Request::post("/api/setup")
            .header(header::HOST, "127.0.0.1:9090")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(login));
        let res = app.clone().oneshot(req.unwrap()).await.unwrap();
        let admin = res.headers()[header::SET_COOKIE].to_str().unwrap();
        let admin = admin.split(';').next().unwrap().to_owned();
        let mut params = CertificateParams::new(Vec::new()).unwrap();
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        let issuer = CertifiedIssuer::self_signed(params, KeyPair::generate().unwrap()).unwrap();
        let port = free_port();
        Self {
            app,
            page,
            access,
            monitor,
            admin,
            issuer,
            port,
        }
    }

    fn certificate(&self, names: &[&str]) -> (String, String) {
        let key = KeyPair::generate().unwrap();
        let names: Vec<_> = names.iter().map(|name| (*name).to_owned()).collect();
        let params = CertificateParams::new(names).unwrap();
        let cert = params.signed_by(&key, &self.issuer).unwrap();
        let key = pem("PRIVATE KEY", &key.serialize_der());
        (pem("CERTIFICATE", cert.der()), key)
    }

    async fn ask(&self, method: Method, body: Option<Value>) -> (StatusCode, Value) {
        let req = Request::builder()
            .method(method)
            .uri("/api/door")
            .header(header::HOST, "127.0.0.1:9090")
            .header(header::COOKIE, &self.admin)
            .header(header::CONTENT_TYPE, "application/json")
            .body(body.map_or(Body::empty(), |body| Body::from(body.to_string())));
        let res = self.app.clone().oneshot(req.unwrap()).await.unwrap();
        let status = res.status();
        let text = to_bytes(res.into_body(), 1 << 20).await.unwrap();
        (status, serde_json::from_slice(&text).unwrap_or_default())
    }

    /// Wie `ask`, aber ohne Anmeldung: Mit einer Adresse von außen brauchen Admins zwei Faktoren.
    async fn set(&self, body: Option<Value>) -> (StatusCode, Value) {
        let door = self.access.door.get().unwrap();
        let done = match body {
            Some(body) => door.set(serde_json::from_value(body).unwrap()).await,
            None => door.forget().await,
        };
        match done {
            Ok(()) => {
                let view = door.view().await.ok().unwrap();
                (StatusCode::OK, serde_json::to_value(view).unwrap())
            }
            Err(e) => {
                let res = web::ApiError::from(e).into_response();
                let status = res.status();
                let text = to_bytes(res.into_body(), 1 << 20).await.unwrap();
                (status, serde_json::from_slice(&text).unwrap())
            }
        }
    }

    /// Schickt eine Anfrage über eine echte Verbindung und liefert die ganze Antwort.
    async fn visit(&self, name: &str, request: &str) -> Result<String, String> {
        self.visit_with(name, request, rustls::ALL_VERSIONS).await
    }

    async fn visit_with(
        &self,
        name: &str,
        request: &str,
        versions: &[&'static rustls::SupportedProtocolVersion],
    ) -> Result<String, String> {
        let mut roots = RootCertStore::empty();
        roots.add(self.issuer.der().clone()).unwrap();
        #[allow(deprecated)] // nur ein Test
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = ClientConfig::builder_with_provider(provider)
            .with_protocol_versions(versions)
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        let stream = TcpStream::connect(("127.0.0.1", self.port)).await;
        let stream = stream.map_err(|e| e.to_string())?;
        let name = ServerName::try_from(name.to_owned()).unwrap();
        let connector = TlsConnector::from(Arc::new(config));
        let shake = timeout(Duration::from_secs(10), connector.connect(name, stream));
        let mut stream = shake.await.unwrap().map_err(|e| e.to_string())?;
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut answer = Vec::new();
        let read = timeout(Duration::from_secs(10), stream.read_to_end(&mut answer));
        let _ = read.await.unwrap();
        Ok(String::from_utf8_lossy(&answer).into_owned())
    }

    async fn get(&self, host: &str, path: &str, more: &str) -> Result<String, String> {
        let request =
            format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n{more}\r\n");
        self.visit(host.split(':').next().unwrap(), &request).await
    }
}

fn inside() -> Given {
    Given {
        inside: true,
        ..Given::default()
    }
}

#[tokio::test]
async fn an_uploaded_certificate_opens_the_dashboard_to_the_outside() {
    let w = World::new().await;
    let (status, v) = w.ask(Method::GET, None).await;
    assert_eq!((status, &v["mode"]), (StatusCode::OK, &json!("off")));
    assert!(w.get(HOME, "/", "").await.is_err());

    let host = format!("{HOME}:{}", w.port);
    let status_host = format!("{STATUS}:{}", w.port);
    let (chain, key) = w.certificate(&[HOME, STATUS]);
    let new = |chain: &str, key: &str| {
        json!({"mode": "own", "address": format!("https://{host}/"), "status": status_host,
            "port": w.port, "redirect": false, "chain": chain, "key": key})
    };
    // Was nicht passt, aendert nichts.
    let (other, _) = w.certificate(&[HOME, STATUS]);
    let (narrow, narrow_key) = w.certificate(&[HOME]);
    for (chain, key, expected) in [
        (&other, &key, "gehören nicht zusammen"),
        (&narrow, &narrow_key, "gilt nicht für status.example.org"),
    ] {
        let (status, v) = w.ask(Method::PUT, Some(new(chain, key))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(v["error"].as_str().unwrap().contains(expected), "{v}");
    }
    assert!(w.get(&host, "/", "").await.is_err());

    let (status, v) = w.ask(Method::PUT, Some(new(&chain, &key))).await;
    assert_eq!(status, StatusCode::OK, "{v}");
    assert_eq!((&v["mode"], &v["address"]), (&json!("own"), &json!(host)));
    let secret = key.lines().nth(1).unwrap();
    assert!(!v.to_string().contains(&secret[..30]) && v["certificate"]["until"].is_i64());

    // Ab jetzt braucht der Admin einen zweiten Faktor.
    assert_eq!(w.ask(Method::GET, None).await.0, StatusCode::FORBIDDEN);

    let text = w.get(&host, "/", "").await.unwrap();
    assert!(text.starts_with("HTTP/1.1 200"), "{text}");
    assert!(text.contains("strict-transport-security: max-age=63072000"));
    let text = w.get(&status_host, "/", "").await.unwrap();
    assert!(text.starts_with("HTTP/1.1 200") && text.contains("/status.js"));
    assert!(text.contains(&format!("frame-ancestors https://{host}")));
    let page = "Accept: text/html\r\n";
    let text = w.get(&host, "/gibt-es-nicht", page).await.unwrap();
    assert!(text.starts_with("HTTP/1.1 404") && text.contains("Diese Seite gibt es nicht"));

    // Fremde Namen erfahren nichts, und niemand gibt sich als dieses Geraet aus.
    assert!(w.get("andere.example.org", "/", "").await.is_err());
    assert!(w
        .visit("127.0.0.1", "GET / HTTP/1.1\r\n\r\n")
        .await
        .is_err());
    let local = "GET /api/session HTTP/1.1\r\nHost: 127.0.0.1:9090\r\nConnection: close\r\n\r\n";
    let text = w.visit(HOME, local).await.unwrap();
    assert!(text.starts_with("HTTP/1.1 403"), "{text}");
    let login = json!({"name": "Chef", "password": "falsch, aber lang genug"}).to_string();
    let request = format!(
        "POST /api/login HTTP/1.1\r\nHost: {host}\r\nOrigin: https://{host}\r\n\
         X-Forwarded-For: 203.0.113.9\r\nX-Real-IP: 203.0.113.9\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{login}",
        login.len()
    );
    let text = w.visit(HOME, &request).await.unwrap();
    assert!(text.starts_with("HTTP/1.1 401"), "{text}");

    // Ein neues Zertifikat gilt sofort, ohne dass der Port kurz zugeht.
    let (chain, key) = w.certificate(&[HOME, STATUS]);
    let (_, next) = w.set(Some(new(&chain, &key))).await;
    assert_ne!(next["certificate"]["print"], v["certificate"]["print"]);
    assert!(w.get(&host, "/", "").await.is_ok());
    // Ohne neue Dateien bleibt es beim alten.
    let mut same = new("", "");
    same.as_object_mut()
        .unwrap()
        .retain(|k, _| k != "chain" && k != "key");
    let (status, v) = w.set(Some(same)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(v["certificate"], next["certificate"]);

    let (status, v) = w.set(None).await;
    assert_eq!((status, &v["mode"]), (StatusCode::OK, &json!("off")));
    assert!(v["certificate"].is_null());
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(w.get(&host, "/", "").await.is_err());
    assert!(w.access.own().is_none() && w.monitor.url().is_none());
}

#[tokio::test]
async fn only_tls_1_3_on_request_and_at_once() {
    use rustls::version::{TLS12, TLS13};
    let w = World::new().await;
    let host = format!("{HOME}:{}", w.port);
    let (chain, key) = w.certificate(&[HOME]);
    let new = json!({"mode": "own", "address": host, "port": w.port, "chain": chain, "key": key});
    let (status, v) = w.set(Some(new)).await;
    assert_eq!((status, &v["strict"]), (StatusCode::OK, &json!(false)));
    let request = format!("GET / HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
    let (two, three) = ([&TLS12], [&TLS13]);
    let old = || w.visit_with(HOME, &request, &two);
    let modern = || w.visit_with(HOME, &request, &three);
    assert!(old().await.is_ok() && modern().await.is_ok());

    // Der Port bleibt offen, der Schalter gilt ab der nächsten Verbindung.
    for strict in [true, false] {
        let new = json!({"mode": "own", "address": host, "port": w.port, "strict": strict});
        let (status, v) = w.set(Some(new)).await;
        assert_eq!((status, &v["strict"]), (StatusCode::OK, &json!(strict)));
        assert!(modern().await.unwrap().starts_with("HTTP/1.1 200"));
        assert_eq!(old().await.is_err(), strict);
    }
}

#[tokio::test]
async fn the_door_opens_again_after_a_restart_and_reads_files() {
    let w = World::new().await;
    let host = format!("{HOME}:{}", w.port);
    let (chain, key) = w.certificate(&[HOME]);
    let new = json!({"mode": "own", "address": host, "port": w.port, "chain": chain, "key": key});
    assert_eq!(w.set(Some(new)).await.0, StatusCode::OK);
    // Der Port ist noch belegt, der zweite Start sagt das, statt abzustuerzen.
    let second = Door::new(&w.access, w.monitor.clone(), inside());
    second.start(w.app.clone(), w.page.clone()).await;
    let problem = serde_json::to_value(second.view().await.ok().unwrap()).unwrap();
    assert!(problem["problem"]
        .as_str()
        .unwrap()
        .contains("schon belegt"));

    let port = free_port();
    let folder = std::env::temp_dir().join(format!("bmi-door-{port}"));
    std::fs::create_dir_all(&folder).unwrap();
    let files = (folder.join("cert.pem"), folder.join("key.pem"));
    let (chain, key) = w.certificate(&[HOME]);
    std::fs::write(&files.0, chain).unwrap();
    std::fs::write(&files.1, key).unwrap();
    let new = json!({"mode": "own", "address": host, "port": port});
    assert_eq!(w.set(Some(new)).await.0, StatusCode::OK);
    let given = Given {
        files: Some(files),
        ..inside()
    };
    let w = World {
        port: free_port(),
        ..w
    };
    let third = Door::new(&w.access, w.monitor.clone(), given);
    third.start(w.app.clone(), w.page.clone()).await;
    let view = serde_json::to_value(third.view().await.ok().unwrap()).unwrap();
    assert_eq!(view["files"], true);
    assert!(!view["certificate"]["print"].is_null());
    std::fs::remove_dir_all(folder).unwrap();
}

#[tokio::test]
async fn bad_settings_for_the_door_are_refused() {
    let w = World::new().await;
    for (body, expected) in [
        (json!({"mode": "proxy"}), "Gib die Adresse an"),
        (
            json!({"mode": "proxy", "address": "203.0.113.7"}),
            "keine Adresse",
        ),
        (
            json!({"mode": "proxy", "address": HOME, "status": HOME}),
            "andere Adresse",
        ),
        (
            json!({"mode": "own", "address": HOME, "port": 9090}),
            "Port 9090",
        ),
        (json!({"mode": "own", "address": HOME, "port": 0}), "Port 0"),
        (
            json!({"mode": "own", "address": HOME}),
            "fehlt noch ein Zertifikat",
        ),
        (
            json!({"mode": "own", "address": HOME, "key": "x"}),
            "gehören zusammen",
        ),
    ] {
        let (status, v) = w.ask(Method::PUT, Some(body)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{v}");
        assert!(v["error"].as_str().unwrap().contains(expected), "{v}");
    }
    let (status, _) = w
        .ask(Method::PUT, Some(json!({"mode": "off", "x": 1})))
        .await;
    assert!(status.is_client_error());
    let proxy = json!({"mode": "proxy", "address": HOME, "status": STATUS});
    assert_eq!(w.ask(Method::PUT, Some(proxy)).await.0, StatusCode::OK);
    assert_eq!(w.access.own().as_deref(), Some(HOME));
    assert_eq!(
        w.monitor.url().as_deref(),
        Some("https://status.example.org")
    );
    let (_, v) = w.set(Some(json!({"mode": "off"}))).await;
    assert_eq!(v["mode"], "off");
    assert!(w.access.own().is_none());
}
