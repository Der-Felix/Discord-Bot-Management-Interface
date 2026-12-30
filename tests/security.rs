//! Nummerierte Angriffe, wie sie jemand aus dem Internet versuchen würde.
//!
//! Jeder hat eine feste Nummer. Welche Nummern es gibt, prüft der letzte Test.

use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::{
    body::{to_bytes, Body},
    http::{HeaderMap, Method, Request},
    Router,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use bot_manager::{
    auth::Auth,
    door::{Door, Given},
    manager::{Connector, Exit, Manager, Session, Status},
    uptime::{self, Monitor},
    web,
};
use futures::{
    future::{join_all, BoxFuture},
    FutureExt,
};
use rcgen::{CertificateParams, KeyPair};
use serde_json::{json, Value};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    time::timeout,
};
use tower::ServiceExt;

const PASSWORD: &str = "nur für die Tests";
const HOME: &str = "bots.example.org";

/// Sammelt, was nicht gehalten hat, damit ein Lauf alles auf einmal zeigt.
#[derive(Default)]
struct Proof(Vec<String>);

impl Proof {
    fn check(&mut self, number: u32, what: &str, bad: impl Into<Bad>) {
        let bad = bad.into().0;
        println!(
            "{} {number:3} {what}",
            if bad.is_empty() { "ok   " } else { "FEHLT" }
        );
        if !bad.is_empty() {
            self.0.push(format!("{number} {what}: {}", bad.join(" | ")));
        }
    }

    fn end(self) {
        assert!(self.0.is_empty(), "\n{}", self.0.join("\n"));
    }
}

/// Alles, was durchkam. Leer heißt: gehalten.
struct Bad(Vec<String>);

impl From<bool> for Bad {
    fn from(held: bool) -> Self {
        Self(if held { vec![] } else { vec!["ja".into()] })
    }
}

impl From<Vec<String>> for Bad {
    fn from(bad: Vec<String>) -> Self {
        Self(bad)
    }
}

/// Hält den Lauf fest, damit Tests Server melden können.
#[derive(Default)]
struct Fake(Mutex<Option<Session>>);

impl Connector for Fake {
    fn run(&self, s: Session) -> BoxFuture<'static, Exit> {
        *self.0.lock().unwrap() = Some(s.clone());
        async move {
            s.update(|l| l.status = Status::Online);
            s.cancelled().await;
            Exit::Retry("Gestoppt".into())
        }
        .boxed()
    }
}

struct Answer {
    status: u16,
    headers: HeaderMap,
    text: String,
}

impl Answer {
    fn json(&self) -> Value {
        serde_json::from_str(&self.text).unwrap_or_default()
    }

    fn header(&self, name: &str) -> &str {
        self.headers.get(name).map_or("", |v| v.to_str().unwrap())
    }

    fn cookie(&self) -> String {
        self.header("set-cookie").split(';').next().unwrap().into()
    }
}

/// Eine Anfrage, bei der sich jede Kopfzeile fälschen lässt.
async fn hit(
    app: &Router,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: impl Into<Vec<u8>>,
) -> Answer {
    let mut req = Request::builder()
        .method(Method::from_bytes(method.as_bytes()).unwrap())
        .uri(path);
    if !headers.iter().any(|(name, _)| *name == "host") {
        req = req.header("host", "127.0.0.1:9090");
    }
    if !headers.iter().any(|(name, _)| *name == "content-type") {
        req = req.header("content-type", "application/json");
    }
    for (name, value) in headers {
        req = req.header(*name, value.as_bytes());
    }
    let req = req.body(Body::from(body.into())).unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let (parts, body) = res.into_parts();
    let bytes = to_bytes(body, 1 << 24).await.unwrap();
    Answer {
        status: parts.status.as_u16(),
        headers: parts.headers,
        text: String::from_utf8_lossy(&bytes).into_owned(),
    }
}

/// Wie `hit`, aber von einem angemeldeten Gerät.
async fn ask(app: &Router, who: &str, method: &str, path: &str, body: Value) -> Answer {
    let body = match body {
        Value::Null => String::new(),
        body => body.to_string(),
    };
    hit(app, method, path, &[("cookie", who)], body).await
}

fn enter(name: &str, password: &str) -> String {
    json!({"name": name, "password": password}).to_string()
}

/// Kopfzeilen, wie sie Caddy für einen Besucher aus dem Internet setzt.
fn visitor(address: &str) -> [(&str, &str); 3] {
    [
        ("host", HOME),
        ("origin", "https://bots.example.org"),
        ("x-forwarded-for", address),
    ]
}

/// Dashboard und Statusseite mit einem Admin, zwei Konten und einem laufenden Bot.
struct Site {
    app: Router,
    page: Router,
    monitor: Arc<Monitor>,
    admin: String,
    anna: String,
    bert: String,
    bot: String,
}

fn parts(url: Option<&str>) -> (Router, Router, Arc<Manager>, Arc<Monitor>, Arc<Fake>) {
    let fake = Arc::new(Fake::default());
    let manager = Manager::with_retry(fake.clone(), Duration::from_millis(20));
    let monitor = Monitor::in_memory(manager.clone(), uptime::discord());
    let access = web::Access::new(Auth::in_memory(), url).unwrap();
    let app = web::router(manager.clone(), access.clone(), monitor.clone());
    let page = web::status_page(monitor.clone(), access);
    (app, page, manager, monitor, fake)
}

async fn invite(app: &Router, admin: &str, body: Value) -> String {
    let v = ask(app, admin, "POST", "/api/invites", body).await.json();
    let link = v["link"].as_str().unwrap();
    link.split_once("#invite=").unwrap().1.to_owned()
}

async fn join(app: &Router, token: &str, name: &str) -> Answer {
    let body = json!({"token": token, "name": name, "password": PASSWORD});
    hit(app, "POST", "/api/join", &[], body.to_string()).await
}

impl Site {
    async fn new() -> Self {
        let (app, page, manager, monitor, fake) = parts(None);
        let res = hit(&app, "POST", "/api/setup", &[], enter("Chef", PASSWORD)).await;
        let admin = res.cookie();
        let mut joined = vec![];
        for name in ["Anna", "Bert"] {
            let token = invite(&app, &admin, json!({"admin": false, "bots": 1})).await;
            joined.push(join(&app, &token, name).await.cookie());
        }
        let bert = joined.pop().unwrap();
        let anna = joined.pop().unwrap();
        let token = format!("TESTTESTTESTTESTTESTTEST.GEHEIM.{:030}", 1);
        let new = json!({"name": "Luna", "token": token, "modules": ["music", "ping"]});
        let v = ask(&app, &admin, "POST", "/api/bots", new).await.json();
        let bot = v["id"].as_str().unwrap().to_owned();
        manager.start(&bot).await.unwrap();
        while manager.list()[0].status != Status::Online {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let session = fake.0.lock().unwrap().clone().unwrap();
        session.identify(7);
        session.update(|l| l.guild_available(5, "Geheimer Server".into()));
        Self {
            app,
            page,
            monitor,
            admin,
            anna,
            bert,
            bot,
        }
    }

    async fn users(&self) -> Vec<Value> {
        let v = ask(&self.app, &self.admin, "GET", "/api/users", Value::Null).await;
        v.json()["users"].as_array().unwrap().clone()
    }

    async fn user(&self, name: &str) -> String {
        let all = self.users().await;
        let user = all.iter().find(|u| u["name"] == name).unwrap();
        format!("/api/users/{}", user["id"].as_str().unwrap())
    }
}

/// Alle Wege unter `/api/`, aus dem Quelltext gelesen. So fehlt auch kein künftiger.
fn routes() -> Vec<String> {
    let mut files = vec![std::fs::read_to_string("src/web.rs").unwrap()];
    for file in std::fs::read_dir("src/web").unwrap() {
        files.push(std::fs::read_to_string(file.unwrap().path()).unwrap_or_default());
    }
    let mut all: Vec<String> = files
        .iter()
        .flat_map(|text| text.split('"'))
        .filter(|text| text.starts_with("/api/") && !text.contains(char::is_whitespace))
        .map(ToOwned::to_owned)
        .collect();
    all.sort();
    all.dedup();
    assert!(all.len() > 70, "{}", all.len());
    all
}

/// Setzt für jeden Platzhalter etwas ein.
fn filled(route: &str, bot: &str) -> String {
    let mut path = route.replace("{id}", bot).replace("{server}", "5");
    while let (Some(start), Some(end)) = (path.find('{'), path.find('}')) {
        path.replace_range(start..=end, "x");
    }
    path
}

const OPEN: [&str; 9] = [
    "/api/session",
    "/api/setup",
    "/api/login",
    "/api/join",
    "/api/forgot",
    "/api/passkey/start",
    "/api/passkey/enter",
    "/api/discord/start",
    "/api/discord/enter",
];
const METHODS: [&str; 5] = ["GET", "HEAD", "POST", "PUT", "DELETE"];

/// Der Code, den eine Authenticator-App gerade zeigt.
fn app_code(secret: &str, ahead: u64) -> String {
    use hmac::{Hmac, Mac};
    let mut bits = String::new();
    for letter in secret.replace(' ', "").bytes() {
        let value = match letter {
            b'A'.. => letter - b'A',
            _ => letter - b'2' + 26,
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

fn count(all: &[Answer], status: u16) -> usize {
    all.iter().filter(|a| a.status == status).count()
}

#[tokio::test(flavor = "multi_thread")]
async fn signing_in() {
    let mut p = Proof::default();
    let t = Site::new().await;
    let login = |body: String| hit(&t.app, "POST", "/api/login", &[], body);

    let wrong = login(enter("Chef", "falsch, aber lang")).await;
    let unknown = login(enter("Niemand", "falsch, aber lang")).await;
    let same = (wrong.status, &wrong.text) == (unknown.status, &unknown.text);
    p.check(
        1,
        "Antwort verrät nicht, ob es ein Konto gibt",
        same && wrong.status == 401,
    );

    let mut bad = vec![];
    for name in [
        "Chef' OR '1'='1",
        "Chef\"--",
        "Chef'; DROP TABLE accounts;--",
    ] {
        let res = hit(
            &t.app,
            "POST",
            "/api/login",
            &[],
            enter(name, "x' OR 'x'='x"),
        )
        .await;
        if !matches!(res.status, 401 | 429) {
            bad.push(format!("{name}: {}", res.status));
        }
    }
    p.check(2, "SQL im Namen und im Passwort", bad);
    // Ein neuer Stand, die Fehlversuche von eben zählen sonst mit.
    let t = Site::new().await;
    let login = |body: String| hit(&t.app, "POST", "/api/login", &[], body);

    let mut bad = vec![];
    let zero = "0".repeat(64);
    for token in ["' OR 1=1 --", "", "%00", "../../x", &zero] {
        let cookie = format!("bmi_session={token}");
        let res = ask(&t.app, &cookie, "GET", "/api/bots", Value::Null).await;
        if res.status != 401 {
            bad.push(format!("{token}: {}", res.status));
        }
    }
    p.check(3, "erfundene Sitzungen", bad);

    let planted = format!("bmi_session={}", "a".repeat(64));
    let given = [("cookie", planted.as_str())];
    let res = hit(
        &t.app,
        "POST",
        "/api/login",
        &given,
        enter("Chef", PASSWORD),
    )
    .await;
    let after = ask(&t.app, &planted, "GET", "/api/bots", Value::Null).await;
    p.check(
        4,
        "untergeschobene Sitzung gilt nach der Anmeldung nicht",
        res.status == 204 && res.cookie() != planted && after.status == 401,
    );

    let mine = login(enter("Anna", PASSWORD)).await.cookie();
    let gone = ask(&t.app, &mine, "POST", "/api/logout", Value::Null).await;
    let after = ask(&t.app, &mine, "GET", "/api/bots", Value::Null).await;
    p.check(
        5,
        "abgemeldete Sitzung lässt sich nicht wieder verwenden",
        gone.status == 204 && after.status == 401,
    );

    let stolen = login(enter("Anna", PASSWORD)).await.cookie();
    let new = json!({"old": PASSWORD, "new": "etwas ganz Neues 7"});
    let res = ask(&t.app, &t.anna, "PUT", "/api/password", new).await;
    let after = ask(&t.app, &stolen, "GET", "/api/bots", Value::Null).await;
    p.check(
        6,
        "neues Passwort wirft gestohlene Sitzungen hinaus",
        res.status == 204 && after.status == 401,
    );

    let again = hit(&t.app, "POST", "/api/setup", &[], enter("Dieb", PASSWORD)).await;
    p.check(7, "zweites Einrichten", again.status == 400);

    let mut bad = vec![];
    for (password, what) in [
        ("kurz", "kurz"),
        ("passwort1234", "bekannt"),
        ("aaaaaaaaaaaaaaaa", "gleich"),
        ("123456789012", "Reihe"),
        ("Dora12345678", "Name"),
    ] {
        let token = invite(&t.app, &t.admin, json!({"admin": false, "bots": 0})).await;
        let body = json!({"token": token, "name": "Dora", "password": password});
        let res = hit(&t.app, "POST", "/api/join", &[], body.to_string()).await;
        if res.status != 400 {
            bad.push(format!("{what}: {}", res.status));
        }
    }
    p.check(8, "schwache Passwörter", bad);

    let start = Instant::now();
    let long = login(enter("Bert", &"x".repeat(60_000))).await;
    p.check(
        9,
        "riesiges Passwort kostet keine Rechenzeit",
        matches!(long.status, 401 | 413) && start.elapsed() < Duration::from_secs(1),
    );

    let mut bad = vec![];
    for name in [
        "\u{421}hef",         // kyrillisches С
        "\u{ff23}hef",        // breite Schrift
        "C\u{200b}hef",       // unsichtbares Zeichen
        "Chef\u{202e}",       // dreht die Schreibrichtung
        "CHEF",               // andere Schreibweise
        " Chef ",             // Leerzeichen außen
        "Ch\u{435}f",         // kyrillisches е
        "Che\u{0192}\u{ad}",  // weiches Trennzeichen
        "Chef<b>",            // HTML
        "Chef\r\nX: y",       // Zeilenumbruch
        "Chef\u{0}",          // Nullzeichen
        "\u{1d402}\u{1d421}", // mathematische Buchstaben
    ] {
        let token = invite(&t.app, &t.admin, json!({"admin": false, "bots": 0})).await;
        let res = join(&t.app, &token, name).await;
        if res.status != 400 {
            bad.push(format!("{name:?}: {}", res.status));
        }
    }
    p.check(10, "Namen, die wie ein anderes Konto aussehen", bad);
    let token = invite(&t.app, &t.admin, json!({"admin": false, "bots": 0})).await;
    let twice = join(&t.app, &token, "Max  M").await;
    p.check(
        11,
        "Namen mit doppeltem Leerzeichen",
        twice.status == 400 && join(&t.app, &token, "Мария").await.status == 204,
    );
    p.end();
}

/// Dieselbe Anfrage mehrmals genau gleichzeitig: Nur eine darf gewinnen.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn races() {
    let mut p = Proof::default();
    let (app, _, _, _, _) = parts(None);
    let all = join_all((0..8).map(|n| {
        let (app, body) = (app.clone(), enter(&format!("Chef {n}"), PASSWORD));
        tokio::spawn(async move { hit(&app, "POST", "/api/setup", &[], body).await })
    }));
    let all: Vec<_> = all.await.into_iter().map(Result::unwrap).collect();
    p.check(
        12,
        "gleichzeitiges Einrichten: nur ein Admin",
        count(&all, 204) == 1,
    );

    let t = Site::new().await;
    let at_once = |path: &'static str, bodies: Vec<String>| {
        let app = t.app.clone();
        async move {
            let all = bodies.into_iter().map(|body| {
                let app = app.clone();
                tokio::spawn(async move { hit(&app, "POST", path, &[], body).await })
            });
            let all = join_all(all).await;
            all.into_iter().map(Result::unwrap).collect::<Vec<_>>()
        }
    };
    let token = invite(&t.app, &t.admin, json!({"admin": false, "bots": 0})).await;
    let bodies = (0..8).map(|n| {
        json!({"token": token, "name": format!("Neu {n}"), "password": PASSWORD}).to_string()
    });
    let all = at_once("/api/join", bodies.collect()).await;
    p.check(
        13,
        "Einladung gleichzeitig eingelöst: nur ein Konto",
        count(&all, 204) == 1 && t.users().await.len() == 4,
    );

    let path = format!("{}/password", t.user("Bert").await);
    let v = ask(&t.app, &t.admin, "POST", &path, Value::Null)
        .await
        .json();
    let token = v["link"].as_str().unwrap().split_once("#reset=").unwrap().1;
    let bodies = (0..6)
        .map(|n| json!({"token": token, "password": format!("ganz neues Wort {n}")}).to_string());
    let all = at_once("/api/join", bodies.collect()).await;
    p.check(
        14,
        "Link für ein neues Passwort gilt nur einmal",
        count(&all, 204) == 1,
    );

    let own = json!({"password": PASSWORD});
    let v = ask(&t.app, &t.anna, "POST", "/api/second", own)
        .await
        .json();
    let secret = v["secret"].as_str().unwrap().to_owned();
    let code = json!({"code": app_code(&secret, 0)});
    let v = ask(&t.app, &t.anna, "PUT", "/api/second", code)
        .await
        .json();
    let with = |code: &str| json!({"name": "Anna", "password": PASSWORD, "code": code}).to_string();
    let all = at_once("/api/login", vec![with(&app_code(&secret, 1)); 4]).await;
    p.check(
        15,
        "Code der App gleichzeitig benutzt: gilt einmal",
        count(&all, 204) == 1,
    );
    let spare = v["spares"][0].as_str().unwrap();
    let all = at_once("/api/login", vec![with(spare); 4]).await;
    p.check(
        16,
        "Ersatzcode gleichzeitig benutzt: gilt einmal",
        count(&all, 204) == 1,
    );

    // Zehn Bots zugleich, erlaubt ist einer.
    let all = join_all((0..10).map(|n| {
        let (app, who) = (t.app.clone(), t.bert.clone());
        let body = json!({"name": format!("Bot {n}")});
        tokio::spawn(async move { ask(&app, &who, "POST", "/api/bots", body).await })
    }));
    let all: Vec<_> = all.await.into_iter().map(Result::unwrap).collect();
    // Bert hat gerade ein neues Passwort, seine alte Sitzung ist weg.
    p.check(
        17,
        "alte Sitzung nach neuem Passwort, auch zehnmal zugleich",
        count(&all, 401) == 10,
    );
    let token = invite(&t.app, &t.admin, json!({"admin": false, "bots": 1})).await;
    let cora = join(&t.app, &token, "Cora").await.cookie();
    let all = join_all((0..10).map(|n| {
        let (app, who) = (t.app.clone(), cora.clone());
        let body = json!({"name": format!("Bot {n}")});
        tokio::spawn(async move { ask(&app, &who, "POST", "/api/bots", body).await })
    }));
    let all: Vec<_> = all.await.into_iter().map(Result::unwrap).collect();
    p.check(
        18,
        "Grenze für eigene Bots gleichzeitig umgehen",
        count(&all, 201) == 1,
    );
    p.end();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn guessing_from_the_internet() {
    let mut p = Proof::default();
    let (app, _, _, _, _) = parts(Some("https://bots.example.org"));
    let outside = |path: &'static str, address: &'static str, body: String| {
        let app = app.clone();
        async move { hit(&app, "POST", path, &visitor(address), body).await }
    };
    let res = outside("/api/setup", "203.0.113.1", enter("Dieb", PASSWORD)).await;
    p.check(19, "Einrichten aus dem Internet", res.status == 403);
    hit(&app, "POST", "/api/setup", &[], enter("Chef", PASSWORD)).await;

    let res = outside("/api/login", "203.0.113.2", enter("Chef", PASSWORD)).await;
    let rules = res.header("set-cookie").to_owned();
    let wanted = ["HttpOnly", "Secure", "SameSite=Strict", "Path=/"];
    p.check(
        20,
        "Cookie ist an Domain und HTTPS gebunden",
        rules.starts_with("__Host-")
            && wanted.iter().all(|rule| rules.contains(rule))
            && !rules.contains("Domain"),
    );
    let cookie = res.cookie();
    let mut own = visitor("203.0.113.2").to_vec();
    own.push(("cookie", &cookie));
    let res = hit(&app, "GET", "/api/users", &own, "").await;
    p.check(
        21,
        "Admin ohne zweiten Faktor kommt von außen nicht weiter",
        res.status == 403,
    );

    let guess = |address: &'static str, n: u32| {
        outside(
            "/api/login",
            address,
            enter("Chef", &format!("geraten {n:06}")),
        )
    };
    let all = join_all((0..60).map(|n| tokio::spawn(guess("203.0.113.3", n)))).await;
    let all: Vec<_> = all.into_iter().map(Result::unwrap).collect();
    p.check(
        22,
        "60 Versuche gleichzeitig: höchstens fünf werden geprüft",
        count(&all, 401) <= 5 && count(&all, 401) + count(&all, 429) == 60,
    );
    let right = outside("/api/login", "203.0.113.3", enter("Chef", PASSWORD)).await;
    p.check(
        23,
        "danach hilft auch das richtige Passwort nicht",
        right.status == 429,
    );
    let mut forged = visitor("203.0.113.3").to_vec();
    forged[2] = ("x-forwarded-for", "8.8.8.8, 203.0.113.3");
    let res = hit(&app, "POST", "/api/login", &forged, enter("Chef", PASSWORD)).await;
    p.check(24, "erfundene Absenderadresse", res.status == 429);
    let known = outside("/api/login", "203.0.113.2", enter("Chef", PASSWORD)).await;
    p.check(
        25,
        "wer rät, sperrt den Besitzer nicht aus",
        known.status == 204,
    );

    let mut last = 0;
    for n in 0..8 {
        let address = format!("2001:db8:7:{n}::1");
        let res = hit(
            &app,
            "POST",
            "/api/login",
            &visitor(&address),
            enter("Anna", "geraten 123456"),
        )
        .await;
        last = res.status;
    }
    p.check(26, "raten mit wechselnden IPv6-Adressen", last == 429);

    let mut answers = vec![];
    for name in ["Chef", "Niemand", "' OR 1=1"] {
        let body = json!({"name": name}).to_string();
        let res = outside("/api/forgot", "203.0.113.4", body).await;
        answers.push((res.status, res.text));
    }
    p.check(
        27,
        "„Passwort vergessen“ verrät keine Konten",
        answers.windows(2).all(|two| two[0] == two[1]),
    );
    let mut last = 0;
    for _ in 0..620 {
        last = hit(&app, "GET", "/", &visitor("203.0.113.5"), "")
            .await
            .status;
    }
    p.check(28, "Flut von einer Adresse", last == 429);
    let res = hit(&app, "GET", "/", &visitor("203.0.113.6"), "").await;
    p.check(
        29,
        "eine Flut trifft keine anderen Besucher",
        res.status == 200 && res.header("strict-transport-security").contains("63072000"),
    );
    p.end();
}

#[tokio::test(flavor = "multi_thread")]
async fn rights() {
    let mut p = Proof::default();
    let t = Site::new().await;
    let get = |who: &str, path: &str| {
        let (app, who, path) = (t.app.clone(), who.to_owned(), path.to_owned());
        async move { ask(&app, &who, "GET", &path, Value::Null).await }
    };
    let routes = routes();

    let mut bad = vec![];
    for route in routes.iter().filter(|route| !OPEN.contains(&&***route)) {
        for method in METHODS {
            let path = filled(route, &t.bot);
            let res = hit(&t.app, method, &path, &[], "{}").await;
            // 405: Diesen Weg gibt es nur zum Lesen, und dort mit eigenem Schlüssel.
            let fine = res.status == 401 || res.status == 405 && path == "/api/monitoring/checkmk";
            if !fine || res.text.contains("Luna") {
                bad.push(format!("{method} {path}: {}", res.status));
            }
        }
    }
    p.check(30, "jeder Weg ohne Anmeldung", bad);

    let (mut foreign, mut admin) = (vec![], vec![]);
    for route in &routes {
        for method in METHODS {
            let path = filled(route, &t.bot);
            if route.starts_with("/api/bots/{id}") {
                let res = ask(&t.app, &t.anna, method, &path, json!({})).await;
                if res.status != 404 || res.text.contains("Luna") {
                    foreign.push(format!("{method} {path}: {}", res.status));
                }
            }
        }
    }
    p.check(31, "jeder Weg eines fremden Bots", foreign);
    for path in [
        "/api/users",
        "/api/groups",
        "/api/invites",
        "/api/limits",
        "/api/mailer",
        "/api/watchers",
        "/api/history",
        "/api/legal",
        "/api/offsite",
        "/api/door",
        "/api/discord",
        "/api/feeds",
        "/api/log",
        "/api/music/sources",
        "/api/music/cookies",
        "/api/music/cookies/test",
    ] {
        for method in ["GET", "POST", "PUT", "DELETE"] {
            let res = ask(&t.app, &t.anna, method, path, json!({})).await;
            if res.status != 403 {
                admin.push(format!("{method} {path}: {}", res.status));
            }
        }
    }
    p.check(32, "Verwaltung ohne Adminrechte", admin);

    let bots = get(&t.anna, "/api/bots").await;
    let trouble = get(&t.anna, "/api/trouble").await;
    let activity = get(&t.anna, "/api/activity").await;
    p.check(
        33,
        "Listen nennen keine fremden Bots",
        [bots, trouble, activity]
            .iter()
            .all(|a| a.status == 200 && !a.text.contains("Luna") && !a.text.contains(&t.bot)),
    );

    let mut bad = vec![];
    for path in [
        "/API/users",
        "/api//users",
        "/api/users/",
        "/api/./users",
        "/api/bots/../users",
        "/api/%75sers",
        "/api/users%00",
        "/api/users;x=1",
        "/api/users%2f",
        "//api/users",
        "/api/bots/%2e%2e/users",
        "/api\\users",
    ] {
        let res = get(&t.anna, path).await;
        if !matches!(res.status, 400 | 403 | 404) || res.text.contains("Chef") {
            bad.push(format!("{path}: {}", res.status));
        }
    }
    p.check(34, "andere Schreibweisen gesperrter Wege", bad);

    let mut bad = vec![];
    for header in [
        ("x-http-method-override", "DELETE"),
        ("x-original-url", "/api/users"),
        ("x-rewrite-url", "/api/users"),
        ("x-forwarded-user", "Chef"),
        ("x-remote-user", "Chef"),
        ("remote-user", "Chef"),
        ("authorization", "Basic Q2hlZjpDaGVm"),
        ("x-bmi-worker", "1"),
        ("x-bmi-guest", "1"),
    ] {
        let path = format!("/api/bots/{}", t.bot);
        let res = hit(&t.app, "GET", &path, &[header], "").await;
        if res.status != 401 {
            bad.push(format!("{}: {}", header.0, res.status));
        }
    }
    p.check(35, "Kopfzeilen, die eine Anmeldung vortäuschen", bad);

    let mut bad = vec![];
    for (method, path, body) in [
        ("PUT", "/api/name", json!({"name": "Anna", "admin": true})),
        ("POST", "/api/bots", json!({"name": "X", "owner": "Chef"})),
        ("POST", "/api/bots", json!({"name": "X", "id": t.bot})),
        ("PUT", "/api/tastes", json!({"admin": true})),
    ] {
        let res = ask(&t.app, &t.anna, method, path, body.clone()).await;
        if res.status < 400 {
            bad.push(format!("{method} {path} {body}: {}", res.status));
        }
    }
    let token = invite(&t.app, &t.admin, json!({"admin": false, "bots": 0})).await;
    let body = json!({"token": token, "name": "Dora", "password": PASSWORD, "admin": true});
    let res = hit(&t.app, "POST", "/api/join", &[], body.to_string()).await;
    if res.status < 400 {
        bad.push("Beitritt als Admin".into());
    }
    p.check(36, "untergeschobene Felder wie admin: true", bad);

    let lead = json!({"name": "Leitung", "note": "", "bots": 0, "users": true,
        "history": false, "rights": {}});
    ask(&t.app, &t.admin, "POST", "/api/groups", lead).await;
    let groups = get(&t.admin, "/api/groups").await.json();
    let lead = groups[0]["id"].as_str().unwrap().to_owned();
    let anna = t.user("Anna").await;
    let set = json!({"admin": false, "bots": 0, "groups": [lead]});
    ask(&t.app, &t.admin, "PUT", &anna, set).await;
    let mut bad = vec![];
    for (method, path, body) in [
        ("PUT", anna.clone(), json!({"admin": true, "bots": 0})),
        (
            "PUT",
            t.user("Bert").await,
            json!({"admin": true, "bots": 0}),
        ),
        (
            "PUT",
            t.user("Chef").await,
            json!({"admin": false, "bots": 0}),
        ),
        ("DELETE", t.user("Chef").await, Value::Null),
        (
            "POST",
            "/api/invites".into(),
            json!({"admin": true, "bots": 0}),
        ),
        (
            "POST",
            "/api/invites".into(),
            json!({"admin": false, "bots": 99}),
        ),
        (
            "POST",
            format!("{}/password", t.user("Chef").await),
            Value::Null,
        ),
    ] {
        let res = ask(&t.app, &t.anna, method, &path, body.clone()).await;
        if res.status != 403 {
            bad.push(format!("{method} {path} {body}: {}", res.status));
        }
    }
    p.check(
        37,
        "wer Benutzer verwaltet, macht sich nicht zum Admin",
        bad,
    );

    let share = |level: Value| {
        let path = format!("/api/bots/{}/rights", t.bot);
        let (app, admin) = (t.app.clone(), t.admin.clone());
        async move {
            let body = json!({"name": "Bert", "level": level});
            ask(&app, &admin, "PUT", &path, body).await
        }
    };
    share(json!("view")).await;
    let base = format!("/api/bots/{}", t.bot);
    let mut bad = vec![];
    for (method, end) in [
        ("GET", "/log"),
        ("PUT", "/token"),
        ("POST", "/stop"),
        ("PUT", ""),
        ("DELETE", ""),
        ("GET", "/rights"),
        ("GET", "/servers/5/members/7"),
        ("GET", "/servers/5/queue"),
        ("POST", "/servers/5/actions/ban"),
    ] {
        let res = ask(&t.app, &t.bert, method, &format!("{base}{end}"), json!({})).await;
        if res.status != 403 {
            bad.push(format!("{method} {end}: {}", res.status));
        }
    }
    p.check(38, "Lesen erlaubt heißt nicht ändern", bad);
    share(Value::Null).await;
    let res = get(&t.bert, &base).await;
    p.check(39, "entzogenes Recht gilt sofort", res.status == 404);

    let seats = get(&t.admin, "/api/seats").await.json();
    let seat = format!("/api/seats/{}", seats[0]["id"].as_str().unwrap());
    let res = ask(&t.app, &t.bert, "DELETE", &seat, Value::Null).await;
    let still = get(&t.admin, "/api/bots").await;
    p.check(
        40,
        "fremde Geräte abmelden",
        res.status == 404 && still.status == 200,
    );

    let me = t.user("Chef").await;
    let res = [
        ask(&t.app, &t.admin, "DELETE", &me, Value::Null)
            .await
            .status,
        ask(
            &t.app,
            &t.admin,
            "PUT",
            &me,
            json!({"admin": false, "bots": 0}),
        )
        .await
        .status,
    ];
    p.check(41, "letzter Admin sperrt sich nicht aus", res == [400; 2]);

    let bert = t.user("Bert").await;
    let off = json!({"admin": false, "bots": 0, "disabled": true});
    ask(&t.app, &t.admin, "PUT", &bert, off).await;
    let res = get(&t.bert, "/api/bots").await;
    let login = hit(&t.app, "POST", "/api/login", &[], enter("Bert", PASSWORD)).await;
    p.check(
        42,
        "gesperrtes Konto ist sofort draußen",
        res.status == 401 && login.status == 403,
    );
    p.end();
}

#[tokio::test(flavor = "multi_thread")]
async fn other_websites() {
    let mut p = Proof::default();
    let t = Site::new().await;
    let write = |more: Vec<(&'static str, &'static str)>, body: &'static str| {
        let (app, admin) = (t.app.clone(), t.admin.clone());
        async move {
            let mut headers = vec![("cookie", admin.as_str())];
            headers.extend(more);
            hit(&app, "POST", "/api/bots", &headers, body).await.status
        }
    };
    let new = r#"{"name":"Fremd"}"#;
    let mut bad = vec![];
    for origin in [
        "https://evil.example",
        "null",
        "http://127.0.0.1:9090.evil.example",
        "http://evil.example/127.0.0.1:9090",
        "http://127.0.0.1:9091",
        "https://127.0.0.1:9090",
        "http://127.0.0.1",
        "file://",
    ] {
        if write(vec![("origin", origin)], new).await != 403 {
            bad.push(origin.to_owned());
        }
    }
    p.check(43, "Schreiben von fremden Seiten (CSRF)", bad);
    let mut bad = vec![];
    for site in ["cross-site", "same-site", "x"] {
        if write(vec![("sec-fetch-site", site)], new).await != 403 {
            bad.push(site.to_owned());
        }
    }
    p.check(44, "Schreiben ohne Herkunft, aber von fremder Seite", bad);
    let mut bad = vec![];
    for kind in [
        "text/plain",
        "application/x-www-form-urlencoded",
        "multipart/form-data",
        "text/plain;application/json",
        "",
    ] {
        if write(vec![("content-type", kind)], new).await != 415 {
            bad.push(kind.to_owned());
        }
    }
    p.check(45, "JSON als Formular getarnt", bad);

    let evil = [("origin", "https://evil.example"), ("cookie", &*t.admin)];
    let res = hit(&t.app, "GET", "/api/bots", &evil, "").await;
    let mut ask_first = evil.to_vec();
    ask_first.push(("access-control-request-method", "PUT"));
    let before = hit(&t.app, "OPTIONS", "/api/bots", &ask_first, "").await;
    let page = hit(&t.page, "GET", "/status.json", &evil[..1], "").await;
    p.check(
        46,
        "fremde Seiten dürfen keine Antwort lesen",
        [&res, &before, &page].iter().all(|a| {
            let mut names = a.headers.keys();
            !names.any(|name| name.as_str().starts_with("access-control"))
        }),
    );

    let mut bad = vec![];
    for host in [
        "evil.example",
        "127.0.0.1",
        "127.0.0.1:9091",
        "127.0.0.1:9090.evil.example",
        "localhost:9090@evil.example",
        "0.0.0.0:9090",
        "[::1]:9090",
        "",
    ] {
        let res = hit(&t.app, "GET", "/api/session", &[("host", host)], "").await;
        if res.status != 403 {
            bad.push(format!("{host}: {}", res.status));
        }
    }
    p.check(47, "fremder Name zeigt auf diesen Server (Rebinding)", bad);
    let two = [("host", "127.0.0.1:9090"), ("host", "evil.example")];
    let res = hit(&t.app, "GET", "/api/session", &two, "").await;
    p.check(48, "zwei Host-Zeilen", res.status == 403);
    let mut bad = vec![];
    for name in ["x-forwarded-for", "x-forwarded-host", "forwarded"] {
        let res = hit(&t.app, "GET", "/api/session", &[(name, "127.0.0.1")], "").await;
        if res.status != 403 {
            bad.push(name.to_owned());
        }
    }
    p.check(49, "Anfrage aus dem Netz gibt sich als lokal aus", bad);

    let res = hit(&t.app, "GET", "/", &[], "").await;
    let csp = res.header("content-security-policy").to_owned();
    p.check(
        50,
        "Richtlinie erlaubt keine fremden oder eingebetteten Skripte",
        csp.contains("default-src 'self'")
            && !csp.contains("script-src")
            && !csp.contains("unsafe")
            && csp.contains("base-uri 'none'")
            && csp.contains("form-action 'none'")
            && csp.contains("object-src 'none'"),
    );
    p.check(
        51,
        "Dashboard lässt sich nicht in fremde Seiten einbetten",
        csp.contains("frame-ancestors 'none'") && res.header("x-frame-options") == "DENY",
    );
    let page = hit(&t.page, "GET", "/", &[], "").await;
    let missing = hit(&t.app, "GET", "/gibt-es-nicht", &[], "").await;
    p.check(
        52,
        "Browser rät keine Dateitypen und verrät keine Adressen",
        [&res, &page, &missing].iter().all(|a| {
            a.header("x-content-type-options") == "nosniff"
                && a.header("referrer-policy") == "no-referrer"
        }),
    );
    let mut bad = vec![];
    for app in [&t.app, &t.page] {
        for path in [
            "/%3Cscript%3Ealert(1)%3C/script%3E",
            "/x?q=%3Cscript%3Ealert(1)",
            "/%22onload=alert(1)",
        ] {
            let res = hit(app, "GET", path, &[("accept", "text/html")], "").await;
            if res.text.contains("alert(1)") {
                bad.push(path.to_owned());
            }
        }
    }
    p.check(53, "Fehlerseite spiegelt keinen Code", bad);

    // Kein eingebettetes Skript, kein `onclick`, nichts von fremden Servern.
    let mut bad = vec![];
    for file in std::fs::read_dir("web").unwrap() {
        let path = file.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let has = |what: &str| text.contains(what);
        let html = name.ends_with(".html")
            && (has("<script>")
                || has(" onclick=")
                || has(" onload=")
                || has(" onerror=")
                || has("src=\"http")
                || has("href=\"javascript:"));
        let code =
            name.ends_with(".js") && (has("eval(") || has("new Function") || has("document.write"));
        if html || code {
            bad.push(name);
        }
    }
    p.check(54, "Seiten enthalten keinen unsicheren Code", bad);
    p.end();
}

#[tokio::test(flavor = "multi_thread")]
async fn inputs() {
    let mut p = Proof::default();
    let t = Site::new().await;
    let as_admin = [("cookie", t.admin.as_str())];
    let base = format!("/api/bots/{}", t.bot);

    let deep = "[".repeat(50_000);
    let bodies: [&[u8]; 14] = [
        b"",
        b"{}",
        b"[]",
        b"null",
        b"0",
        b"\"x\"",
        b"{\"name\":1e999}",
        b"{\"name\":\"\\ud800\"}",
        b"{\"name\":\"\\u0000\"}",
        b"{\"name\":\"\xff\xfe\"}",
        b"{\"name\":\"a\",\"name\":\"b\"}",
        b"{\"days\":-99999999999999999999}",
        b"{\"__proto__\":{\"admin\":true}}",
        deep.as_bytes(),
    ];
    let mut bad = vec![];
    for route in routes() {
        // Diese würden den Stand beenden, mit dem die nächsten Angriffe arbeiten.
        if route.starts_with("/api/logout") || route == "/api/me" || route == "/api/offsite/run" {
            continue;
        }
        for method in ["POST", "PUT", "DELETE"] {
            if method == "DELETE" && route == "/api/bots/{id}" {
                continue;
            }
            let path = filled(&route, &t.bot);
            for (n, body) in bodies.iter().enumerate() {
                // Eine leere Änderung ist erlaubt und ginge zum echten Discord.
                if path.ends_with("/profile") && matches!(n, 1 | 2) {
                    continue;
                }
                let res = hit(&t.app, method, &path, &as_admin, *body).await;
                // 503: In diesem Test gibt es keinen Ort für Sicherungen.
                let fine = res.status < 500 || res.status == 503;
                if !fine || res.text.contains("panicked") || res.text.contains("src/") {
                    bad.push(format!("{method} {path} mit {n}: {}", res.status));
                }
            }
        }
    }
    p.check(55, "kaputte Daten an jeden Weg: kein Absturz", bad);
    let alive = hit(&t.app, "GET", "/api/bots", &as_admin, "").await;
    p.check(
        56,
        "danach läuft alles weiter",
        alive.status == 200 && alive.text.contains("Luna"),
    );

    let mut bad = vec![];
    for (path, method, size) in [
        ("/api/bots".to_owned(), "POST", 3 << 20),
        ("/api/login".to_owned(), "POST", 3 << 20),
        (format!("{base}/servers/5/sounds/ok"), "PUT", 26 << 20),
        (format!("{base}/profile"), "PUT", 40 << 20),
    ] {
        let res = hit(&t.app, method, &path, &as_admin, vec![b' '; size]).await;
        if res.status != 413 {
            bad.push(format!("{method} {path}: {}", res.status));
        }
    }
    p.check(57, "zu große Inhalte", bad);

    let mut bad = vec![];
    for name in [
        "..%2F..%2Fx",
        "..%5C..%5Cx",
        "%2e%2e",
        "C:x",
        "x%00.mp3",
        "nul.",
        "x.exe",
        "%2Fetc%2Fpasswd",
        "a%0Ab",
    ] {
        let path = format!("{base}/servers/5/sounds/{name}");
        for method in ["PUT", "DELETE"] {
            let res = hit(&t.app, method, &path, &as_admin, "x").await;
            if !matches!(res.status, 400 | 404) {
                bad.push(format!("{method} {name}: {}", res.status));
            }
        }
    }
    p.check(58, "Ausbruch aus dem Ordner für Sounds", bad);

    let mut bad = vec![];
    for file in [
        "<svg xmlns='http://www.w3.org/2000/svg' onload='alert(1)'/>",
        "<!doctype html><script>alert(1)</script>",
        "#EXTM3U\nfile:///etc/passwd\n",
        "ffconcat version 1.0\nfile /etc/passwd\n",
        "MZ\u{0}\u{0}Programm",
    ] {
        let path = format!("{base}/servers/5/sounds/ok");
        let res = hit(&t.app, "PUT", &path, &as_admin, file).await;
        if res.status < 400 {
            bad.push(format!("{file:.12}: {}", res.status));
        }
    }
    p.check(59, "andere Dateien als Sound getarnt", bad);

    let inside = [
        "http://127.0.0.1/",
        "https://127.0.0.1/",
        "https://localhost/",
        "https://localhost./",
        "https://[::1]/",
        "https://[::ffff:127.0.0.1]/",
        "https://[fd00::1]/",
        "https://[fe80::1]/",
        "https://10.0.0.1/",
        "https://172.16.0.1/",
        "https://192.168.0.1/",
        "https://169.254.169.254/latest/meta-data/",
        "https://100.64.0.1/",
        "https://0.0.0.0/",
        "https://2130706433/",
        "https://0x7f000001/",
        "https://0177.0.0.1/",
        "https://127.1/",
        "https://user:pass@example.org/",
        "file:///etc/passwd",
        "ftp://example.org/",
        "gopher://127.0.0.1:25/",
    ];
    let mut bad = vec![];
    for url in inside {
        let res = hit(
            &t.app,
            "PUT",
            "/api/music/sources",
            &as_admin,
            json!([url]).to_string(),
        )
        .await;
        if res.status != 400 {
            bad.push(format!("{url}: {}", res.status));
        }
    }
    p.check(60, "Musikquellen im eigenen Netz (SSRF)", bad);

    let mut bad = vec![];
    let token = "x".repeat(68);
    for url in [
        format!("http://discord.com/api/webhooks/123456/{token}"),
        format!("https://discord.com.evil.example/api/webhooks/123456/{token}"),
        format!("https://discord.com@evil.example/api/webhooks/123456/{token}"),
        format!("https://evil.example/https://discord.com/api/webhooks/123456/{token}"),
        format!("https://discord.com:8443/api/webhooks/123456/{token}"),
        format!("https://discord.com/api/webhooks/../../users/@me?{token}"),
        format!("https://discord.com/api/webhooks/123456/{token}/../../../users"),
        "https://127.0.0.1/api/webhooks/1/x".into(),
    ] {
        let body = json!({ "url": url }).to_string();
        let res = hit(
            &t.app,
            "PUT",
            &format!("{base}/uptime/webhook"),
            &as_admin,
            body,
        )
        .await;
        if res.status != 400 {
            bad.push(format!("{url:.60}: {}", res.status));
        }
    }
    p.check(61, "Webhook auf einen anderen Server", bad);

    let feed = json!({"slug": "neues", "title": "]]><script>alert(1)</script>",
        "about": "&<x/>\u{0}", "link": "", "shown": true, "incidents": false});
    let v = ask(&t.app, &t.admin, "POST", "/api/feeds", feed).await;
    let id = v.json()["feeds"][0]["id"]
        .as_str()
        .unwrap_or("x")
        .to_owned();
    let post = json!({"title": "<img onerror=x>", "text": "</description><item>", "link": ""});
    ask(
        &t.app,
        &t.admin,
        "POST",
        &format!("/api/feeds/{id}/posts"),
        post,
    )
    .await;
    let xml = hit(&t.page, "GET", "/feed/neues.xml", &[], "").await.text;
    p.check(
        62,
        "Code in RSS-Feeds",
        !xml.contains("<script") && !xml.contains("<img") && xml.matches("<item>").count() <= 1,
    );
    let mut bad = vec![];
    for (n, link) in [
        "javascript:alert(1)",
        "data:text/html,x",
        "JaVaScRiPt:x",
        "vbscript:x",
    ]
    .iter()
    .enumerate()
    {
        let feed = json!({"slug": format!("n{n}"), "title": "x", "about": "", "link": link,
            "shown": true, "incidents": false});
        let post = json!({"title": "x", "text": "x", "link": link});
        let path = format!("/api/feeds/{id}/posts");
        for (path, body) in [("/api/feeds", feed), (&*path, post)] {
            if ask(&t.app, &t.admin, "POST", path, body).await.status < 400 {
                bad.push(format!("{path} {link}"));
            }
        }
    }
    p.check(63, "Links mit Code in Feeds", bad);

    let text = json!({"imprint": "<script>alert(1)</script>\n\n[x](javascript:alert(1))",
        "privacy": "# <img src=x onerror=alert(1)>"});
    ask(&t.app, &t.admin, "PUT", "/api/legal", text).await;
    let one = hit(&t.app, "GET", "/impressum", &[], "").await.text;
    let two = hit(&t.app, "GET", "/datenschutz", &[], "").await.text;
    p.check(
        64,
        "Code in Impressum und Datenschutzerklärung",
        !one.contains("<script>alert")
            && !one.contains("href=\"javascript")
            && !two.contains("<img src=x"),
    );

    let evil = "<img src=x onerror=alert(1)>";
    let v = ask(&t.app, &t.admin, "POST", "/api/bots", json!({"name": evil})).await;
    let v = v.json();
    if let Some(id) = v["id"].as_str() {
        let path = format!("/api/bots/{id}/uptime/public");
        ask(&t.app, &t.admin, "PUT", &path, json!({"shown": true})).await;
        t.monitor.tick(1_750_000_000).await;
    }
    let status = hit(&t.page, "GET", "/status.json", &[], "").await;
    let page = hit(&t.page, "GET", "/", &[("accept", "text/html")], "").await;
    p.check(
        65,
        "Code im Namen eines Bots",
        status
            .header("content-type")
            .starts_with("application/json")
            && status.header("x-content-type-options") == "nosniff"
            && !page.text.contains("<img src=x"),
    );

    let mut bad = vec![];
    let secret = "GEHEIMES-TOKEN-DAS-NIRGENDS-STEHEN-DARF";
    for (path, body) in [
        (format!("{base}/token"), json!({ "token": secret })),
        (format!("{base}/ai-key"), json!({ "key": [secret] })),
        ("/api/login".into(), json!({"name": {}, "password": secret})),
    ] {
        for method in ["PUT", "POST"] {
            let res = hit(&t.app, method, &path, &as_admin, body.to_string()).await;
            if res.text.contains(secret) {
                bad.push(format!("{method} {path}"));
            }
        }
    }
    p.check(66, "Fehlermeldung wiederholt keine Geheimnisse", bad);
    p.end();
}

#[tokio::test(flavor = "multi_thread")]
async fn links_to_the_queue() {
    let mut p = Proof::default();
    let t = Site::new().await;
    let base = format!("/api/bots/{}/servers/5/queue", t.bot);
    let make = |level: &'static str| {
        let (app, admin, base) = (t.app.clone(), t.admin.clone(), base.clone());
        async move {
            let body = json!({"name": "Party", "level": level, "days": 1, "listed": false});
            let v = ask(&app, &admin, "POST", &base, body).await.json();
            let id = v["links"].as_array().unwrap().last().unwrap()["id"].clone();
            (
                v["key"].as_str().unwrap().to_owned(),
                id.as_str().unwrap().to_owned(),
            )
        }
    };
    let (look, look_id) = make("look").await;
    let (wish, _) = make("wish").await;
    let at = |key: &str, body: Value| {
        let (page, key) = (t.page.clone(), key.to_owned());
        let method = if body.is_null() { "GET" } else { "POST" };
        let body = if body.is_null() {
            String::new()
        } else {
            body.to_string()
        };
        async move { hit(&page, method, "/queue.json", &[("x-bmi-queue", &key)], body).await }
    };
    let mut bad = vec![];
    for key in [
        "",
        "x",
        "' OR 1=1 --",
        &look_id,
        &look[1..],
        &"0".repeat(64),
    ] {
        let res = at(key, Value::Null).await;
        if res.status != 404 {
            bad.push(format!("{key:.12}: {}", res.status));
        }
    }
    p.check(67, "erfundene Links zur Warteschlange", bad);
    let mut bad = vec![];
    for action in ["play", "pause", "skip", "shuffle", "remove", "resume"] {
        let body = json!({"action": action, "query": "Lied", "number": 1, "title": "x"});
        let res = at(&look, body).await;
        if !matches!(res.status, 403 | 422) {
            bad.push(format!("{action}: {}", res.status));
        }
    }
    p.check(68, "zuschauen erlaubt heißt nicht steuern", bad);
    let mut bad = vec![];
    for query in [
        "http://127.0.0.1:9090/",
        "https://169.254.169.254/",
        "file:///etc/passwd",
        "https://evil.example/x.mp3",
        "https://www.youtube.com/playlist?list=PLx",
        "https://youtube.com.evil.example/watch?v=dQw4w9WgXcQ",
    ] {
        let res = at(&wish, json!({"action": "play", "query": query})).await;
        if !matches!(res.status, 400 | 429) {
            bad.push(format!("{query}: {}", res.status));
        }
    }
    p.check(69, "Wünsche mit fremden Adressen", bad);

    let mut bad = vec![];
    let cookie = format!("bmi_session={look}");
    let bearer = format!("Bearer {look}");
    for header in [
        ("x-bmi-queue", look.as_str()),
        ("cookie", cookie.as_str()),
        ("authorization", bearer.as_str()),
    ] {
        for path in ["/api/bots", &base, "/api/monitoring/checkmk"] {
            let res = hit(&t.app, "GET", path, &[header], "").await;
            if res.status != 401 {
                bad.push(format!("{} {path}: {}", header.0, res.status));
            }
        }
    }
    p.check(70, "Link zur Warteschlange öffnet nicht das Dashboard", bad);
    let res = at(&look, Value::Null).await;
    p.check(
        71,
        "Warteschlange wird nirgends zwischengespeichert",
        res.header("cache-control") == "no-store",
    );
    let path = format!("{base}/{look_id}");
    let foreign = ask(&t.app, &t.anna, "DELETE", &path, Value::Null).await;
    let own = ask(&t.app, &t.admin, "DELETE", &path, Value::Null).await;
    let after = at(&look, Value::Null).await;
    p.check(
        72,
        "gelöschter Link gilt sofort nicht mehr",
        foreign.status == 404 && own.status == 200 && after.status == 404,
    );
    let mut last = 0;
    for n in 0..300 {
        last = at(&format!("{n:064}"), Value::Null).await.status;
    }
    p.check(73, "Links durchprobieren", last == 429);
    let status = hit(&t.page, "GET", "/status.json", &[], "").await;
    p.check(
        74,
        "Statusseite verrät ohne Freigabe nichts",
        !status.text.contains("Luna") && !status.text.contains("Geheimer Server"),
    );
    let mut bad = vec![];
    for path in [
        "/..%2f..%2fsrc/main.rs",
        "/bild/..%2f..%2fx",
        "/feed/..%2fx.xml",
        "/api/bots",
        "/%2e%2e/%2e%2e/etc/passwd",
        "/app.js",
    ] {
        for method in METHODS {
            let res = hit(&t.page, method, path, &[], "").await;
            if res.status < 400 {
                bad.push(format!("{method} {path}: {}", res.status));
            }
        }
    }
    p.check(75, "Statusseite gibt keine anderen Dateien heraus", bad);
    p.end();
}

struct Folder(std::path::PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Was ein Dieb der Datenbank findet.
#[tokio::test(flavor = "multi_thread")]
async fn a_stolen_database() {
    let mut p = Proof::default();
    let dir = std::env::temp_dir().join(format!("discord-bmi-dieb-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let dir = Folder(dir);
    let file = dir.0.join("discord-bmi.db");
    let manager = Manager::new(Arc::new(Fake::default()));
    manager.restore(file.clone()).await.unwrap();
    let auth = Auth::open(&file).unwrap();
    // Sonst fragt der Test draußen nach bekannten Datenlecks.
    let db = rusqlite::Connection::open(&file).unwrap();
    assert_eq!(db.execute("UPDATE policy SET leaked = 0", []).unwrap(), 1);
    drop(db);
    let monitor = Monitor::open(&file, manager.clone(), uptime::discord(), None).unwrap();
    let access = web::Access::new(auth, None).unwrap();
    let app = web::router(manager.clone(), access, monitor);
    let admin = hit(&app, "POST", "/api/setup", &[], enter("Chef", PASSWORD)).await;
    let admin = admin.cookie();
    let token = format!("TESTTESTTESTTESTTESTTEST.GEHEIM.{:030}", 1);
    let new = json!({"name": "Luna", "token": token, "modules": ["music"]});
    let v = ask(&app, &admin, "POST", "/api/bots", new).await.json();
    let bot = v["id"].as_str().unwrap().to_owned();
    let key = "sk-ant-GANZGEHEIMGANZGEHEIM";
    let path = format!("/api/bots/{bot}/ai-key");
    ask(&app, &admin, "PUT", &path, json!({ "key": key })).await;
    let link = invite(&app, &admin, json!({"admin": true, "bots": 0})).await;
    let own = json!({"password": PASSWORD});
    let second = ask(&app, &admin, "POST", "/api/second", own).await.json();
    let secret = second["secret"].as_str().unwrap().replace(' ', "");
    let watcher = json!({"name": "Checkmk"});
    let v = ask(&app, &admin, "POST", "/api/watchers", watcher).await;
    let watcher = v.json()["token"].as_str().unwrap().to_owned();
    manager.save().await;

    let mut all = vec![];
    for entry in std::fs::read_dir(&dir.0).unwrap() {
        let entry = entry.unwrap();
        if entry.file_name().to_string_lossy().contains(".db") {
            all.extend(std::fs::read(entry.path()).unwrap_or_default());
        }
    }
    let has = |text: &str| all.windows(text.len()).any(|w| w == text.as_bytes());
    assert!(has("Luna"), "nichts gespeichert");
    p.check(
        76,
        "Tokens und Schlüssel der Bots stehen nicht im Klartext",
        !has(&token) && !has("TESTTEST") && !has(key),
    );
    let session = admin.split_once('=').unwrap().1;
    p.check(
        77,
        "Sitzungen lassen sich aus der Datenbank nicht übernehmen",
        !has(session),
    );
    p.check(
        78,
        "Einladungen und Schlüssel der Überwachung nur als Prüfsumme",
        !has(&link) && !has(&watcher),
    );
    p.check(
        79,
        "Passwörter nur mit Argon2id und 64 MiB",
        !has(PASSWORD) && has("$argon2id$v=19$m=65536,t=3"),
    );
    p.check(
        80,
        "Schlüssel der Authenticator-App verschlüsselt",
        !has(&secret),
    );
    let history = ask(&app, &admin, "GET", "/api/history", Value::Null)
        .await
        .text;
    let bots = ask(&app, &admin, "GET", "/api/bots", Value::Null)
        .await
        .text;
    p.check(
        81,
        "Verlauf und Listen nennen keine Geheimnisse",
        [&token, key, &link, &watcher, &secret, PASSWORD]
            .iter()
            .all(|secret| !history.contains(*secret) && !bots.contains(*secret)),
    );
    let mut keys = std::collections::HashSet::new();
    for _ in 0..200 {
        let body = json!({"admin": false, "bots": 0});
        let answer = ask(&app, &admin, "POST", "/api/invites", body).await;
        let Some(link) = answer.json()["link"].as_str().map(ToOwned::to_owned) else {
            break;
        };
        keys.insert(link.split_once("#invite=").unwrap().1[..12].to_owned());
    }
    p.check(82, "Links lassen sich nicht vorhersagen", keys.len() >= 20);
    p.end();
}

/// Der eigene Port mit Zertifikat, über echte Verbindungen.
struct Tls {
    port: u16,
    roots: rustls::RootCertStore,
}

fn pem(kind: &str, der: &[u8]) -> String {
    let text = STANDARD.encode(der);
    format!("-----BEGIN {kind}-----\n{text}\n-----END {kind}-----\n")
}

impl Tls {
    async fn open() -> (Self, Arc<Door>) {
        let manager = Manager::new(Arc::new(Fake::default()));
        let monitor = Monitor::in_memory(manager.clone(), uptime::discord());
        let access = web::Access::new(Auth::in_memory(), None).unwrap();
        let app = web::router(manager, access.clone(), monitor.clone());
        let page = web::status_page(monitor.clone(), access.clone());
        let given = Given {
            inside: true,
            ..Given::default()
        };
        let door = Door::new(&access, monitor, given);
        let _ = access.door.set(door.clone());
        door.start(app, page).await;
        let key = KeyPair::generate().unwrap();
        let cert = CertificateParams::new(vec![HOME.to_owned()]).unwrap();
        let cert = cert.self_signed(&key).unwrap();
        let socket = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = socket.local_addr().unwrap().port();
        drop(socket);
        let new = json!({"mode": "own", "address": format!("https://{HOME}:{port}/"),
            "status": "", "port": port, "redirect": false,
            "chain": pem("CERTIFICATE", cert.der()),
            "key": pem("PRIVATE KEY", &key.serialize_der())});
        let set = door.set(serde_json::from_value(new).unwrap()).await;
        assert!(set.is_ok());
        let mut roots = rustls::RootCertStore::empty();
        roots.add(cert.der().clone()).unwrap();
        // Die Tür hält den Zugang nur schwach fest.
        std::mem::forget(access);
        (Self { port, roots }, door)
    }

    async fn plain(&self) -> TcpStream {
        TcpStream::connect(("127.0.0.1", self.port)).await.unwrap()
    }

    /// Schickt Bytes über TLS und liest, bis der Server aufhört oder schweigt.
    async fn send(&self, text: &str) -> Option<String> {
        #[allow(deprecated)] // nur ein Test
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(self.roots.clone())
            .with_no_client_auth();
        let name = HOME.try_into().unwrap();
        let connector = tokio_rustls::TlsConnector::from(Arc::new(config));
        let shake = connector.connect(name, self.plain().await);
        let mut stream = timeout(Duration::from_secs(5), shake).await.ok()?.ok()?;
        let text = text.replace("HOST", &format!("{HOME}:{}", self.port));
        stream.write_all(text.as_bytes()).await.ok()?;
        let mut answer = vec![];
        let _ = timeout(Duration::from_secs(2), stream.read_to_end(&mut answer)).await;
        Some(String::from_utf8_lossy(&answer).into_owned())
    }

    /// Eine selbst gebaute Begrüßung mit genau diesen Verfahren. Liefert das erste Byte
    /// der Antwort: 0x16 heißt angenommen, 0x15 abgelehnt.
    async fn hello(&self, version: u8, ciphers: &[u16]) -> Option<u8> {
        let mut more = vec![];
        let mut extension = |kind: u16, data: Vec<u8>| {
            more.extend(kind.to_be_bytes());
            more.extend((data.len() as u16).to_be_bytes());
            more.extend(data);
        };
        let host = HOME.as_bytes();
        let long = host.len() as u8;
        let mut name = vec![0, long + 3, 0, 0, long];
        name.extend(host);
        extension(0, name);
        extension(10, vec![0, 4, 0, 23, 0, 24]);
        extension(11, vec![1, 0]);
        extension(13, vec![0, 6, 4, 3, 5, 3, 4, 1]);
        extension(23, vec![]);
        let mut body = vec![3, version];
        body.extend([7; 32]);
        body.push(0);
        body.extend((ciphers.len() as u16 * 2).to_be_bytes());
        body.extend(ciphers.iter().flat_map(|c| c.to_be_bytes()));
        body.extend([1, 0]);
        body.extend((more.len() as u16).to_be_bytes());
        body.extend(more);
        let mut hello = vec![0x16, 3, 1];
        hello.extend((body.len() as u16 + 4).to_be_bytes());
        hello.extend([1, 0]);
        hello.extend((body.len() as u16).to_be_bytes());
        hello.extend(body);
        let mut stream = self.plain().await;
        stream.write_all(&hello).await.unwrap();
        let mut first = [0];
        let read = timeout(Duration::from_secs(5), stream.read_exact(&mut first)).await;
        read.ok()?.ok()?;
        Some(first[0])
    }
}

/// Wie viele Anfragen der Server in diesen Bytes gesehen hat.
fn answers(text: &Option<String>) -> usize {
    text.as_deref().unwrap_or("").matches("HTTP/1.1 ").count()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_open_port() {
    let mut p = Proof::default();
    let (t, _door) = Tls::open().await;
    let fine = t
        .send("GET / HTTP/1.1\r\nHost: HOST\r\nConnection: close\r\n\r\n")
        .await;
    assert!(fine.unwrap().starts_with("HTTP/1.1 200"));
    let strong = t.hello(3, &[0xC02B]).await;
    assert_eq!(strong, Some(0x16), "die Probe selbst muss stimmen");

    let mut bad = vec![];
    for (version, name) in [(0, "SSL 3.0"), (1, "TLS 1.0"), (2, "TLS 1.1")] {
        if t.hello(version, &[0xC02B, 0xC009, 0x002F]).await == Some(0x16) {
            bad.push(name.to_owned());
        }
    }
    p.check(83, "veraltete Fassungen von TLS", bad);
    let mut bad = vec![];
    for (cipher, name) in [
        (0x0000, "ohne Verschlüsselung"),
        (0x0005, "RC4"),
        (0x000A, "3DES"),
        (0x002F, "RSA mit CBC"),
        (0x009C, "RSA ohne Forward Secrecy"),
        (0xC009, "ECDHE mit CBC und SHA-1"),
        (0xC023, "ECDHE mit CBC"),
        (0x0034, "ohne Zertifikat"),
    ] {
        if t.hello(3, &[cipher]).await == Some(0x16) {
            bad.push(name.to_owned());
        }
    }
    p.check(84, "schwache Verfahren in TLS 1.2", bad);

    let mut stream = t.plain().await;
    let get = "GET / HTTP/1.1\r\nHost: bots.example.org\r\n\r\n";
    stream.write_all(get.as_bytes()).await.unwrap();
    let mut answer = vec![];
    let _ = timeout(Duration::from_secs(3), stream.read_to_end(&mut answer)).await;
    p.check(
        85,
        "unverschlüsselt an den verschlüsselten Port",
        !String::from_utf8_lossy(&answer).contains("HTTP/1.1 200"),
    );

    let next = "GET /api/users HTTP/1.1\r\nHost: HOST\r\n\r\n";
    let mut bad = vec![];
    for (what, head, body) in [
        (
            "zwei Längen",
            "Content-Length: 0\r\nContent-Length: 40",
            next,
        ),
        ("Länge mit Vorzeichen", "Content-Length: +0", next),
        ("Liste von Längen", "Content-Length: 0, 40", next),
        ("unbekannte Kodierung", "Transfer-Encoding: xchunked", next),
        ("Leerzeichen vor :", "Transfer-Encoding : chunked", next),
        ("nicht zuletzt", "Transfer-Encoding: chunked, x", next),
    ] {
        let text = format!("POST /api/login HTTP/1.1\r\nHost: HOST\r\n{head}\r\n\r\n{body}");
        let res = t.send(&text).await;
        if answers(&res) > 1 {
            bad.push(format!("{what}: {res:?}"));
        }
    }
    p.check(86, "Anfrage in einer anderen verstecken", bad);
    // Länge und Kodierung zugleich: Danach darf auf dieser Leitung nichts mehr gelten.
    let both = format!(
        "POST /api/login HTTP/1.1\r\nHost: HOST\r\nContent-Length: 5\r\n\
         Transfer-Encoding: chunked\r\n\r\n0\r\n\r\n{next}"
    );
    p.check(
        87,
        "Länge und Kodierung widersprechen sich",
        answers(&t.send(&both).await) <= 1,
    );
    let mut bad = vec![];
    for (what, line) in [
        ("Zeilenumbruch im Wert", "X-A: a\rX-B: b"),
        ("Nullzeichen", "X-A: a\0b"),
        ("Fortsetzung", "X-A: a\r\n Host: evil.example"),
        ("ohne Doppelpunkt", "X-A"),
    ] {
        let text = format!("GET / HTTP/1.1\r\nHost: HOST\r\n{line}\r\nConnection: close\r\n\r\n");
        if t.send(&text)
            .await
            .is_some_and(|a| a.starts_with("HTTP/1.1 200"))
        {
            bad.push(what.to_owned());
        }
    }
    p.check(88, "kaputte Kopfzeilen", bad);

    let huge = format!(
        "GET / HTTP/1.1\r\nHost: HOST\r\nX-A: {}\r\n\r\n",
        "a".repeat(200_000)
    );
    let many = format!(
        "GET / HTTP/1.1\r\nHost: HOST\r\n{}\r\n",
        "X-A: a\r\n".repeat(2_000)
    );
    let held = |a: Option<String>| a.is_none_or(|a| !a.starts_with("HTTP/1.1 200"));
    p.check(
        89,
        "riesige und sehr viele Kopfzeilen",
        held(t.send(&huge).await) && held(t.send(&many).await),
    );
    let absolute = "GET http://evil.example/api/session HTTP/1.1\r\nHost: HOST\r\n\r\n";
    let connect = "CONNECT 127.0.0.1:22 HTTP/1.1\r\nHost: HOST\r\n\r\n";
    p.check(
        90,
        "als Durchgang zu anderen Servern benutzen",
        held(t.send(absolute).await) && held(t.send(connect).await),
    );

    // Eine halbe Anfrage und dann Schweigen.
    let start = Instant::now();
    let mut slow = t.plain().await;
    slow.write_all(&[0x16, 3, 1]).await.unwrap();
    let mut rest = vec![];
    let closed = timeout(Duration::from_secs(20), slow.read_to_end(&mut rest)).await;
    p.check(
        91,
        "Leitung offen halten, ohne etwas zu sagen",
        closed.is_ok() && start.elapsed() < Duration::from_secs(20),
    );

    let mut open = vec![];
    for _ in 0..80 {
        open.push(t.plain().await);
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    let get = "GET / HTTP/1.1\r\nHost: HOST\r\nConnection: close\r\n\r\n";
    let full = t.send(get).await;
    drop(open);
    tokio::time::sleep(Duration::from_millis(500)).await;
    p.check(
        92,
        "eine Adresse belegt nicht alle Plätze",
        full.is_none() && t.send(get).await.is_some_and(|a| a.contains(" 200 ")),
    );

    // Zufällige Bytes, immer dieselben, damit sich ein Fund wiederholen lässt.
    let mut seed = 0x2545_F491_4F6C_DD1D_u64;
    for round in 0..150 {
        let mut noise = vec![];
        for _ in 0..(round * 7 % 900) {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            noise.push(seed as u8);
        }
        if round % 2 == 0 {
            noise.splice(0..0, [0x16, 3, 1, 1, 0, 1]);
        }
        let mut stream = t.plain().await;
        let _ = stream.write_all(&noise).await;
    }
    p.check(
        93,
        "150-mal Datenmüll: der Server antwortet weiter",
        t.send(get).await.is_some_and(|a| a.contains(" 200 ")),
    );
    p.end();
}

/// Was sich am Quelltext, am Build und an der Installation prüfen lässt.
#[test]
fn delivery() {
    let mut p = Proof::default();
    let read = |path: &str| std::fs::read_to_string(path).unwrap_or_else(|_| panic!("{path}"));
    let mut sources = vec![];
    let mut folders = vec![std::path::PathBuf::from("src")];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            match path.extension().is_some_and(|end| end == "rs") {
                true => sources.push((
                    path.display().to_string(),
                    std::fs::read_to_string(&path).unwrap(),
                )),
                false if path.is_dir() => folders.push(path),
                false => {}
            }
        }
    }
    let with = |what: &str| {
        let found = sources.iter().filter(|(_, text)| text.contains(what));
        found.map(|(name, _)| name.clone()).collect::<Vec<_>>()
    };
    let unchecked = ["danger_accept_invalid", ".dangerous()", "use_native_tls"];
    let bad: Vec<_> = unchecked.iter().flat_map(|what| with(what)).collect();
    p.check(94, "Zertifikate anderer Server werden immer geprüft", bad);

    let build = read(".github/workflows/build.yml");
    let mut bad = vec![];
    for line in build.lines().filter(|line| line.contains("uses:")) {
        let pin = line.split('@').nth(1).unwrap_or("");
        let pin = pin.split_whitespace().next().unwrap_or("");
        if pin.len() != 40 || !pin.bytes().all(|b| b.is_ascii_hexdigit()) {
            bad.push(line.trim().to_owned());
        }
    }
    p.check(95, "fremde Schritte im Build auf festem Stand", bad);
    p.check(
        96,
        "Build hat nur Leserechte und prüft bekannte Schwachstellen",
        build.contains("permissions:\n  contents: read\n")
            && build.contains("cargo deny check advisories")
            && !build.contains("pull_request_target"),
    );
    let docker = read("Dockerfile");
    p.check(
        97,
        "Container läuft ohne Root-Rechte",
        docker.contains("\nUSER discord-bmi\n")
            && docker.rfind("USER") > docker.rfind("COPY")
            && !docker.contains("ADD http"),
    );
    let service = read("deploy/discord-bmi.service");
    let wanted = [
        "NoNewPrivileges=true",
        "ProtectSystem=strict",
        "ProtectHome=true",
        "UMask=0077",
        "StateDirectoryMode=0700",
        "SystemCallFilter=@system-service",
        "CapabilityBoundingSet=CAP_NET_BIND_SERVICE",
    ];
    let bad: Vec<String> = wanted
        .iter()
        .filter(|rule| !service.contains(**rule))
        .map(|rule| (*rule).to_owned())
        .collect();
    p.check(98, "Dienst unter Linux ist abgeschottet", bad);
    let ignored = read(".gitignore");
    let wanted = [
        ".env",
        "/discord-bmi.db*",
        "/discord-bmi.key",
        "/botdeck.key",
        "/backups/",
    ];
    let bad: Vec<String> = wanted
        .iter()
        .filter(|name| !ignored.lines().any(|line| line == **name))
        .map(|name| (*name).to_owned())
        .collect();
    p.check(99, "Schlüssel und Daten landen nicht im Repository", bad);
    // Eingaben aus dem Netz mit unbekannten Feldern fallen auf, statt still zu gelten.
    let mut bad = vec![];
    for (name, text) in &sources {
        let web = name.replace('\\', "/").starts_with("src/web");
        for part in text.split("Deserialize").skip(1).filter(|_| web) {
            let head = part.split('{').next().unwrap_or("");
            let is_struct = head.contains("struct ") && !head.contains("derive");
            if is_struct && !head.contains("deny_unknown_fields") && part.starts_with([')', ',']) {
                let kind = head.split("struct ").nth(1).unwrap_or("").trim().to_owned();
                bad.push(format!("{name}: {kind}"));
            }
        }
    }
    p.check(100, "unbekannte Felder werden abgelehnt", bad);
    // FFmpeg und yt-dlp starten direkt, nie über eine Eingabeaufforderung.
    let mut bad = vec![];
    for (name, text) in &sources {
        for part in text.split("Command::new(").skip(1) {
            let shell = [
                "\"sh",
                "\"bash",
                "\"/bin",
                "\"cmd",
                "\"powershell",
                "\"pwsh",
            ];
            // Die Sprachausgabe unter Windows: ein festes Skript, der Text kommt als Eingabe.
            let fixed = part
                .split(';')
                .nth(1)
                .is_some_and(|next| next.contains("\"-Command\", SCRIPT])"))
                && text.contains("const SCRIPT: &str = ");
            if shell.iter().any(|shell| part.starts_with(shell)) && !fixed {
                bad.push(format!("{name}: {:.30}", part));
            }
        }
    }
    p.check(105, "Programme starten ohne Shell", bad);
    p.end();
}

/// SQL in allem, was sich speichern oder als Adresse aufrufen lässt, mit einer echten Datei.
#[tokio::test(flavor = "multi_thread")]
async fn sql_everywhere() {
    const EVIL: [&str; 6] = [
        "x'); DROP TABLE accounts;--",
        "x' OR '1'='1",
        "\"; DELETE FROM bots; --",
        "' UNION SELECT hash FROM accounts --",
        "%' ESCAPE '%",
        "?1 :a @b $c",
    ];
    let mut p = Proof::default();
    let dir = std::env::temp_dir().join(format!("discord-bmi-sql-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let dir = Folder(dir);
    let file = dir.0.join("discord-bmi.db");
    let manager = Manager::new(Arc::new(Fake::default()));
    manager.restore(file.clone()).await.unwrap();
    let auth = Auth::open(&file).unwrap();
    let db = rusqlite::Connection::open(&file).unwrap();
    // Sonst fragt der Test draußen nach bekannten Datenlecks.
    assert_eq!(db.execute("UPDATE policy SET leaked = 0", []).unwrap(), 1);
    let tables = || {
        let sql =
            "SELECT group_concat(sql, ' ') FROM (SELECT sql FROM sqlite_master ORDER BY name)";
        db.query_row(sql, [], |r| r.get::<_, String>(0)).unwrap()
    };
    let count = |table: &str| {
        let sql = format!("SELECT count(*) FROM {table}");
        db.query_row(&sql, [], |r| r.get::<_, i64>(0)).unwrap()
    };
    let before = tables();
    let monitor = Monitor::open(&file, manager.clone(), uptime::discord(), None).unwrap();
    let access = web::Access::new(auth, None).unwrap();
    let app = web::router(manager.clone(), access, monitor);
    let admin = hit(&app, "POST", "/api/setup", &[], enter("Chef", PASSWORD)).await;
    let admin = admin.cookie();
    let v = ask(&app, &admin, "POST", "/api/bots", json!({"name": "Luna"})).await;
    let bot = v.json()["id"].as_str().unwrap().to_owned();

    // Jeder Text kommt so wieder heraus, wie er hineinging.
    let mut bad = vec![];
    for (n, evil) in EVIL.iter().enumerate() {
        let item = json!({"title": evil, "x": 0, "y": 0, "w": 3, "h": 2,
            "thing": {"kind": "text", "text": evil}});
        for (method, path, body, read) in [
            (
                "POST",
                "/api/bots",
                json!({"name": evil, "rules": evil}),
                "/api/bots",
            ),
            (
                "POST",
                "/api/groups",
                json!({"name": evil, "note": evil, "bots": 1, "users": false, "history": false, "rights": {}}),
                "/api/users",
            ),
            (
                "POST",
                "/api/watchers",
                json!({ "name": evil }),
                "/api/watchers",
            ),
            (
                "POST",
                "/api/feeds",
                json!({"slug": format!("f{n}"), "title": evil, "about": evil, "link": "", "shown": true, "incidents": false}),
                "/api/feeds",
            ),
            (
                "PUT",
                "/api/legal",
                json!({"imprint": evil, "privacy": evil}),
                "/api/legal",
            ),
            (
                "PUT",
                "/api/tastes/boards",
                json!([{"name": "Test", "items": [item]}]),
                "/api/tastes",
            ),
        ] {
            let done = ask(&app, &admin, method, path, body).await;
            let kept = ask(&app, &admin, "GET", read, Value::Null).await.text;
            let wanted = serde_json::to_string(evil).unwrap();
            if done.status >= 400 || !kept.contains(wanted.trim_matches('"')) {
                bad.push(format!("{path} mit {evil}: {} {}", done.status, done.text));
            }
        }
    }
    manager.save().await;
    p.check(101, "SQL in Namen, Texten und Notizen", bad);

    // Dasselbe als Teil der Adresse. Es trifft nichts und löscht nichts.
    let (accounts, bots) = (count("accounts"), count("bots"));
    let kept = ["groups", "feeds", "watchers", "sessions"].map(count);
    let mut bad = vec![];
    for route in routes() {
        if !route.contains('{') {
            continue;
        }
        for evil in [
            "x'%20OR%20'1'='1",
            "x'%3BDROP%20TABLE%20bots%3B--",
            "%25",
            "*",
        ] {
            let path = route.replace("{id}", evil).replace("{server}", evil);
            let path = filled(&path, evil).replace("/x", &format!("/{evil}"));
            for method in ["GET", "POST", "PUT", "DELETE"] {
                let res = ask(&app, &admin, method, &path, json!({})).await;
                // Zwei Wege antworten beim Lesen mit „nichts freigegeben“.
                let nothing = method == "GET" && res.status == 200 && !res.text.contains('x');
                let refused = (400..500).contains(&res.status) || res.status == 503;
                if !refused && !nothing {
                    bad.push(format!("{method} {path}: {}", res.status));
                }
            }
        }
    }
    manager.save().await;
    p.check(102, "SQL in Adressen", bad);
    let sound = db.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0));
    p.check(
        103,
        "danach fehlt keine Tabelle und keine Zeile",
        tables() == before
            && sound.unwrap() == "ok"
            && (accounts, bots) == (count("accounts"), count("bots"))
            && (accounts, bots) == (1, 1 + EVIL.len() as i64)
            && kept == ["groups", "feeds", "watchers", "sessions"].map(count),
    );
    let alive = ask(&app, &admin, "GET", "/api/bots", Value::Null)
        .await
        .text;
    p.check(104, "der eigene Bot ist noch da", alive.contains(&bot));
    p.end();
}

/// Jede Nummer genau einmal, ohne Lücke.
#[test]
fn every_number_is_used_once() {
    let text = include_str!("security.rs");
    let mut found = vec![];
    for part in text.split("p.check(").skip(1) {
        let number = part.trim_start().split(',').next().unwrap();
        found.extend(number.parse::<u32>().ok());
    }
    found.sort_unstable();
    assert_eq!(found, (1..=105).collect::<Vec<_>>());
}
