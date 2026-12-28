//! Gaeste mit einem Discord-Konto: der Weg ueber ein nachgemachtes Discord und wie weit sie
//! kommen, mit einem und mit mehreren Prozessen.

mod fake;

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    body::{to_bytes, Body},
    http::{header, HeaderMap, Method, Request, StatusCode, Uri},
    response::IntoResponse,
    Json, Router,
};
use bot_manager::{
    auth::Auth,
    discord::DiscordConnector,
    fleet::{Bots, Fleet},
    manager::Manager,
    uptime::{self, Monitor},
    web,
};
use serde_json::{json, Value};
use tower::ServiceExt;

const TOKEN: &str = "TESTTESTTESTTESTTESTTEST.GEHEIM.000000000000000000000000000001";
const MANAGE_GUILD: u64 = 1 << 5;
const MANAGE_ROLES: u64 = 1 << 28;
const ADMIN: u64 = 1 << 3;
const KICK: u64 = 1 << 1;
const SEND: u64 = 1 << 11;

/// Das Discord der Anmeldung.
#[derive(Default)]
struct Login {
    second: Mutex<bool>,
    servers: Mutex<Value>,
    /// Pfad und Inhalt der Anfragen.
    calls: Mutex<Vec<(String, String)>>,
}

async fn login(own: Arc<Login>) -> String {
    let answer = move |headers: HeaderMap, uri: Uri, body: String| {
        let own = own.clone();
        async move {
            let path = uri.path().trim_start_matches("/api/v10").to_owned();
            own.calls.lock().unwrap().push((path.clone(), body.clone()));
            let auth = headers.get(header::AUTHORIZATION);
            let auth = auth.map_or("", |v| v.to_str().unwrap());
            // „123:richtig“
            let known = auth == "Basic MTIzOnJpY2h0aWc=";
            let ok = |v: Value| (StatusCode::OK, Json(v));
            match &*path {
                "/oauth2/token" if !known => (StatusCode::UNAUTHORIZED, Json(json!({}))),
                "/oauth2/token"
                    if body.contains("client_credentials") || body.contains("code=gut") =>
                {
                    ok(json!({"access_token": "zugang", "token_type": "Bearer"}))
                }
                "/oauth2/token" => (
                    StatusCode::BAD_REQUEST,
                    Json(json!({"error": "invalid_grant"})),
                ),
                "/oauth2/token/revoke" => ok(json!({})),
                _ if auth != "Bearer zugang" => (StatusCode::UNAUTHORIZED, Json(json!({}))),
                "/users/@me" => ok(json!({"id": "42", "username": "an<b>na",
                    "mfa_enabled": *own.second.lock().unwrap()})),
                "/users/@me/guilds" => ok(own.servers.lock().unwrap().clone()),
                _ => (StatusCode::NOT_FOUND, Json(json!({}))),
            }
            .into_response()
        }
    };
    let port = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", port.local_addr().unwrap());
    let app = Router::new().fallback(answer);
    tokio::spawn(async move { axum::serve(port, app).await });
    url
}

async fn ask(
    app: &Router,
    cookie: &str,
    method: Method,
    path: &str,
    body: Value,
) -> (StatusCode, Value, Vec<String>) {
    let req = Request::builder()
        .method(method)
        .uri(path)
        .header(header::HOST, "127.0.0.1:9090")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::COOKIE, cookie)
        // Darf niemand von aussen mitbringen.
        .header("x-bmi-guest", "5");
    let body = match body {
        Value::Null => Body::empty(),
        body => Body::from(body.to_string()),
    };
    let res = app.clone().oneshot(req.body(body).unwrap()).await.unwrap();
    let status = res.status();
    let cookies = res.headers().get_all(header::SET_COOKIE).iter();
    let cookies = cookies.map(|c| c.to_str().unwrap().to_owned()).collect();
    let body = to_bytes(res.into_body(), usize::MAX).await.unwrap();
    (
        status,
        serde_json::from_slice(&body).unwrap_or_default(),
        cookies,
    )
}

fn role(id: u64, position: u16, rights: u64) -> Value {
    json!({"id": id.to_string(), "name": format!("rolle-{id}"), "position": position,
           "permissions": rights.to_string(), "color": 0, "colors": {"primary_color": 0}, "hoist": false, "managed": false,
           "mentionable": false, "flags": 0})
}

fn member(user: u64, roles: &[u64]) -> Value {
    json!({"user": {"id": user.to_string(), "username": "x", "discriminator": "0"},
           "roles": roles.iter().map(u64::to_string).collect::<Vec<_>>(),
           "joined_at": "2024-01-01T00:00:00Z", "deaf": false, "mute": false, "flags": 0})
}

/// Name und Wert des Cookies, ohne die Regeln fuer den Browser.
fn pair(cookies: &[String], name: &str) -> String {
    let found = cookies.iter().find(|c| c.starts_with(name)).expect(name);
    for rule in ["HttpOnly", "SameSite=Strict", "Path=/"] {
        assert!(found.contains(rule), "{found}");
    }
    found.split(';').next().unwrap().to_owned()
}

/// Aktionen aus dem Dashboard: Ein Gast darf nur, was ihm Discord dort erlaubt.
async fn act(app: &Router, discord: &fake::Discord, bot: &str, admin: &str, guest: &str) {
    let [mine, lost] = [0, 1].map(fake::guild_id);
    let (first, second) = (mine + 1, mine + 2);
    let message = json!({"id": "900", "channel_id": first.to_string(), "content": "",
        "author": {"id": "99", "username": "Nova", "discriminator": "0", "bot": true},
        "timestamp": "2024-01-01T00:00:00Z", "edited_timestamp": null, "tts": false,
        "mention_everyone": false, "mentions": [], "mention_roles": [], "attachments": [],
        "embeds": [], "pinned": false, "type": 0});
    {
        let mut answers = discord.answers.lock().unwrap();
        let send = format!("POST /channels/{first}/messages");
        answers.insert(send, (200, message));
        for user in [7, 8, 5] {
            let kick = format!("DELETE /guilds/{mine}/members/{user}");
            answers.insert(kick, (204, Value::Null));
        }
        // Den zweiten Kanal sieht nur, wer Admin ist.
        let guild = answers
            .get_mut(&format!("/guilds/{mine}/channels"))
            .unwrap();
        guild.1[1]["permission_overwrites"] =
            json!([{"id": mine.to_string(), "type": 0, "allow": "0", "deny": "1024"}]);
    }
    let all = |server: u64| format!("{bot}/servers/{server}/actions");
    let list = |who: String| {
        let (app, path) = (app.clone(), all(mine));
        async move { ask(&app, &who, Method::GET, &path, Value::Null).await }
    };
    for (who, has_ban, sees) in [(admin, true, true), (guest, false, false)] {
        let (status, v, _) = list(who.to_owned()).await;
        assert_eq!(status, StatusCode::OK, "{v}");
        let has = |key: &str| {
            let mut each = v["actions"].as_array().unwrap().iter();
            each.any(|a| a["key"] == key)
        };
        assert!(has("kick") && has("role-give") && has("message") && !has("speak"));
        assert_eq!((has("ban"), has("lock")), (has_ban, has_ban), "{v}");
        let places = v["places"]["channels"].to_string();
        assert_eq!(places.contains(&second.to_string()), sees, "{places}");
    }
    let run = |who: &str, server: u64, key: &str, body: Value| {
        let (app, who) = (app.clone(), who.to_owned());
        let path = format!("{}/{key}", all(server));
        async move { ask(&app, &who, Method::POST, &path, body).await }
    };
    let (first, second) = (first.to_string(), second.to_string());
    for (server, key, body, expected) in [
        (mine, "eval", json!({}), StatusCode::NOT_FOUND),
        (lost, "kick", json!({"member": "7"}), StatusCode::FORBIDDEN),
        (mine, "ban", json!({"member": "7"}), StatusCode::BAD_REQUEST),
        (
            mine,
            "ban",
            json!({"member": "7", "days": 0}),
            StatusCode::FORBIDDEN,
        ),
        // Mitglied 8 steht über dem Gast, 5 ist der Besitzer, 99 der Bot selbst.
        (
            mine,
            "kick",
            json!({"member": "8"}),
            StatusCode::BAD_REQUEST,
        ),
        (
            mine,
            "kick",
            json!({"member": "5"}),
            StatusCode::BAD_REQUEST,
        ),
        (
            mine,
            "kick",
            json!({"member": "99"}),
            StatusCode::BAD_REQUEST,
        ),
        (
            mine,
            "message",
            json!({"channel": second, "text": "a"}),
            StatusCode::BAD_REQUEST,
        ),
        (
            mine,
            "message",
            json!({"channel": first, "text": "a", "everyone": true}),
            StatusCode::FORBIDDEN,
        ),
    ] {
        let (status, v, _) = run(guest, server, key, body.clone()).await;
        assert_eq!(status, expected, "{key} {body} {v}");
    }
    let calls = || discord.calls.lock().unwrap().clone();
    let changes = |calls: &[String]| {
        let own = calls.iter().filter(|c| c.starts_with("DELETE /guilds/"));
        own.cloned().collect::<Vec<_>>()
    };
    assert!(
        changes(&calls()).is_empty(),
        "nichts davon hat Discord erreicht"
    );

    let (status, v, _) = run(guest, mine, "kick", json!({"member": "7"})).await;
    assert_eq!(status, StatusCode::OK, "{v}");
    assert_eq!(
        changes(&calls()),
        [format!("DELETE /guilds/{mine}/members/7")]
    );
    let body = json!({"channel": first, "text": "Hallo"});
    let (status, v, _) = run(admin, mine, "message", body).await;
    assert_eq!(
        (status, v),
        (StatusCode::OK, json!({"text": "In #kanal-1 gesendet."}))
    );
    // Der Name kommt auch in einem anderen Prozess an.
    let path = format!("{bot}/log");
    let (_, log, _) = ask(app, admin, Method::GET, &path, Value::Null).await;
    let log = log.to_string();
    for text in [
        "Im Dashboard ausgelöst von Discord: anbna (42): Kicken",
        "Im Dashboard ausgelöst von Chef: Nachricht senden",
    ] {
        assert!(log.contains(text), "{text}: {log}");
    }
}

async fn visit(bots: Bots, discord: Arc<fake::Discord>) {
    let own = Arc::new(Login::default());
    let url = login(own.clone()).await;
    let monitor = Monitor::in_memory(bots.clone(), uptime::discord());
    let access = web::Access::new(Auth::in_memory().with_discord(&url), None).unwrap();
    let app = web::router(bots.clone(), access, monitor);
    let (get, put, post) = (Method::GET, Method::PUT, Method::POST);

    let first = json!({"name": "Chef", "password": "nur für die Tests"});
    let (_, _, cookies) = ask(&app, "", post.clone(), "/api/setup", first).await;
    let admin = pair(&cookies, "bmi_session");
    let start = || ask(&app, "", Method::POST, "/api/discord/start", Value::Null);
    assert_eq!(
        start().await.0,
        StatusCode::NOT_FOUND,
        "noch nicht eingerichtet"
    );

    for (client, secret, expected) in [
        ("abc", "richtig", StatusCode::BAD_REQUEST),
        ("123", "", StatusCode::BAD_REQUEST),
        ("123", "falsch", StatusCode::BAD_REQUEST),
        ("123", "richtig", StatusCode::NO_CONTENT),
    ] {
        let body = json!({"client": client, "secret": secret, "second": true});
        let done = ask(&app, &admin, put.clone(), "/api/discord", body).await;
        assert_eq!(done.0, expected, "{client} {secret}: {}", done.1);
    }
    let (_, v, _) = ask(&app, &admin, get.clone(), "/api/discord", Value::Null).await;
    let shown = json!({"application": {"client": "123", "second": true},
                       "redirect": "http://127.0.0.1:9090/"});
    assert_eq!(v, shown, "ohne das Geheimnis");

    let new = json!({"name": "Luna", "token": TOKEN, "modules": ["ping", "welcome", "music", "moderation", "games"],
                     "rules": "Nur intern"});
    let (status, v, _) = ask(&app, &admin, post.clone(), "/api/bots", new).await;
    assert_eq!(status, StatusCode::CREATED, "{v}");
    let bot = format!("/api/bots/{}", v["id"].as_str().unwrap());
    let run = ask(
        &app,
        &admin,
        post.clone(),
        &format!("{bot}/start"),
        Value::Null,
    )
    .await;
    assert_eq!(run.0, StatusCode::OK);
    for _ in 0..200 {
        let bot = &bots.list().await[0];
        if bot.servers.len() == 3 && bot.servers.iter().all(|s| s.available) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let ready = &bots.list().await[0];
    assert_eq!(ready.servers.len(), 3, "{ready:?}");
    // Den ersten Server verwaltet der Gast, den zweiten nicht mehr, vom dritten weiß Discord nichts.
    let [mine, lost, other] = [0, 1, 2].map(fake::guild_id);
    for (id, rights) in [(mine, MANAGE_GUILD | MANAGE_ROLES | KICK | SEND), (lost, 0)] {
        let mut guild = fake::guild(id, 5);
        let roles = json!([
            role(id, 0, 1 << 10),
            role(11, 3, 0),
            role(12, 5, rights),
            role(13, 7, 0),
            role(14, 4, ADMIN),
            role(15, 9, ADMIN)
        ]);
        guild["roles"] = roles.clone();
        let mut answers = discord.answers.lock().unwrap();
        let channels = guild["channels"].clone();
        for (end, answer) in [
            ("", guild),
            ("/roles", roles),
            ("/channels", channels),
            ("/members/42", member(42, &[12])),
            ("/members/99", member(99, &[15])),
            ("/members/7", member(7, &[11])),
            ("/members/8", member(8, &[13])),
            ("/members/5", member(5, &[])),
        ] {
            answers.insert(format!("/guilds/{id}{end}"), (200, answer));
        }
    }
    *own.servers.lock().unwrap() = json!([
        {"id": mine.to_string(), "name": "A", "owner": false, "permissions": "32"},
        {"id": lost.to_string(), "name": "B", "owner": true, "permissions": "0"},
        {"id": other.to_string(), "name": "C", "owner": false, "permissions": "1024"},
        {"id": "777", "name": "D", "owner": true, "permissions": "0"},
    ]);

    let (status, v, cookies) = start().await;
    assert_eq!(status, StatusCode::OK);
    let way = pair(&cookies, "bmi_way");
    let link = v["url"].as_str().unwrap();
    assert!(link.starts_with(&format!(
        "{url}/oauth2/authorize?response_type=code&client_id=123"
    )));
    assert!(link.contains("scope=identify+guilds") && link.contains("code_challenge_method=S256"));
    assert!(
        !link.contains(way.split_once('=').unwrap().1),
        "verrät das Cookie"
    );
    let state = link
        .split("state=")
        .nth(1)
        .unwrap()
        .split('&')
        .next()
        .unwrap();
    let enter = |cookie: &str, code: &str, state: &str| {
        let (app, cookie) = (app.clone(), cookie.to_owned());
        let body = json!({"code": code, "state": state});
        async move { ask(&app, &cookie, Method::POST, "/api/discord/enter", body).await }
    };
    for (cookie, code, state) in [("", "gut", state), (&way, "gut", "x"), (&way, "alt", state)] {
        assert_eq!(enter(cookie, code, state).await.0, StatusCode::BAD_REQUEST);
    }
    // Ohne Zwei-Faktor-Anmeldung bei Discord geht es nicht, ohne freigegebenen Bot auch nicht.
    assert_eq!(enter(&way, "gut", state).await.0, StatusCode::FORBIDDEN);
    *own.second.lock().unwrap() = true;
    assert_eq!(enter(&way, "gut", state).await.0, StatusCode::FORBIDDEN);
    let open = |open: bool| {
        let (app, admin, path) = (app.clone(), admin.clone(), format!("{bot}/guests"));
        async move { ask(&app, &admin, Method::PUT, &path, json!({ "open": open })).await }
    };
    assert_eq!(open(true).await.1, json!({"open": true, "possible": true}));
    let (status, v, cookies) = enter(&way, "gut", state).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{v}");
    let guest = pair(&cookies, "bmi_guest");
    let calls = own.calls.lock().unwrap().clone();
    let count = |end: &str| calls.iter().filter(|(path, _)| path == end).count();
    assert_eq!(
        count("/oauth2/token/revoke"),
        4,
        "jedes Zugangstoken zurückgegeben"
    );
    let verifier = way.split_once('=').unwrap().1;
    assert!(calls
        .iter()
        .any(|(_, body)| body.contains(&format!("code_verifier={verifier}"))));

    let (_, v, _) = ask(&app, &guest, get.clone(), "/api/session", Value::Null).await;
    assert_eq!(
        (&v["guest"], &v["admin"], &v["name"]),
        (&json!(true), &json!(false), &json!("anbna"))
    );
    let (_, v, _) = ask(&app, &guest, get.clone(), "/api/bots", Value::Null).await;
    let seen = v[0]["servers"].as_array().unwrap();
    assert_eq!((v.as_array().unwrap().len(), seen.len()), (1, 2), "{v}");
    assert_eq!(
        (&v[0]["level"], &v[0]["rules"]),
        (&json!("guest"), &json!(""))
    );
    assert!(v[0].get("guilds").is_none() && v[0].get("application_id").is_none());

    // Alles außer dem Einstellen der eigenen Server ist zu.
    let own_server = format!("{bot}/servers/{mine}");
    for (method, path) in [
        (&get, "/api/users".to_owned()),
        (&get, "/api/history".into()),
        (&get, "/api/seats".into()),
        (&get, "/api/discord".into()),
        (&put, "/api/discord".into()),
        (&put, "/api/password".into()),
        (&post, "/api/bots".into()),
        (&put, bot.clone()),
        (&Method::DELETE, bot.clone()),
        (&Method::HEAD, "/api/bots".into()),
        (&post, format!("{bot}/start")),
        (&post, format!("{bot}/stop")),
        (&put, format!("{bot}/token")),
        (&put, format!("{bot}/ai-key")),
        (&put, format!("{bot}/presence")),
        (&get, format!("{bot}/profile")),
        (&get, format!("{bot}/uptime")),
        (&get, format!("{bot}/rights")),
        (&put, format!("{bot}/guests")),
        (&put, format!("{own_server}/profile")),
        (&get, format!("{own_server}/sounds")),
        (&put, format!("{own_server}/sounds/x")),
        (&get, "/api/gibt-es-nicht".into()),
    ] {
        let (status, ..) = ask(&app, &guest, method.clone(), &path, json!({})).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {path}");
    }
    let settings = |server: u64| format!("{bot}/servers/{server}/settings");
    let odd = format!("{bot}/servers/%37{}/settings", &other.to_string()[1..]);
    for (path, expected) in [
        (settings(mine), StatusCode::OK),
        (settings(lost), StatusCode::FORBIDDEN),
        (settings(other), StatusCode::NOT_FOUND),
        (odd, StatusCode::NOT_FOUND),
        (settings(777), StatusCode::NOT_FOUND),
        (
            settings(mine).replace("/api/bots/", "/api/bots/x"),
            StatusCode::NOT_FOUND,
        ),
    ] {
        let (status, v, _) = ask(&app, &guest, get.clone(), &path, Value::Null).await;
        assert_eq!(status, expected, "{path} {v}");
    }
    // Der Admin sieht alle Rollen, die der Bot vergeben kann, der Gast nur seine.
    for (who, expected) in [(&admin, "11 12 13 14"), (&guest, "11")] {
        let (_, v, _) = ask(&app, who, get.clone(), &settings(mine), Value::Null).await;
        let roles = v["places"]["roles"].as_array().unwrap().iter();
        let roles = roles.filter(|r| r["assignable"] == true);
        let mut roles: Vec<_> = roles.map(|r| r["id"].as_str().unwrap()).collect();
        roles.sort();
        assert_eq!(roles.join(" "), expected, "{v}");
    }
    for (role, expected) in [
        ("11", StatusCode::OK),
        ("13", StatusCode::BAD_REQUEST),
        ("14", StatusCode::BAD_REQUEST),
    ] {
        let form = json!({"channel": null, "text": "Hallo", "role": role, "picture": false,
                          "private": "", "bye_channel": null, "bye": ""});
        let path = settings(mine) + "/welcome";
        let (status, v, _) = ask(&app, &guest, put.clone(), &path, form).await;
        assert_eq!(status, expected, "{role} {v}");
    }
    let (status, ..) = ask(
        &app,
        &guest,
        put.clone(),
        &(settings(lost) + "/ping"),
        json!({"language": "english"}),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (_, v, _) = ask(&app, &admin, get.clone(), "/api/history", Value::Null).await;
    assert_eq!(v[0]["who"], "Discord: anbna (42)", "{v}");

    act(&app, &discord, &bot, &admin, &guest).await;

    // Wer die Seite überschüttet, wird gebremst, bevor Discord etwas davon merkt.
    let before = discord.calls.lock().unwrap().len();
    let mut stopped = 0;
    for _ in 0..40 {
        let done = ask(&app, &guest, get.clone(), &settings(mine), Value::Null).await;
        stopped += usize::from(done.0 == StatusCode::TOO_MANY_REQUESTS);
    }
    assert!(stopped >= 15, "{stopped}");
    assert!(discord.calls.lock().unwrap().len() - before <= 25 * 5);
    let path = format!("{own_server}/actions/kick");
    let done = ask(&app, &guest, post.clone(), &path, json!({"member": "7"})).await;
    assert_eq!(done.0, StatusCode::TOO_MANY_REQUESTS);

    // Ende der Freigabe, der Sitzung und der ganzen Anmeldung wirken sofort.
    open(false).await;
    assert_eq!(
        ask(&app, &guest, get.clone(), &settings(mine), Value::Null)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        ask(&app, &guest, get.clone(), "/api/bots", Value::Null)
            .await
            .1,
        json!([])
    );
    open(true).await;
    let again = pair(&enter(&way, "gut", state).await.2, "bmi_guest");
    ask(&app, &again, post.clone(), "/api/logout", Value::Null).await;
    let list = |who: String| {
        let app = app.clone();
        async move {
            ask(&app, &who, Method::GET, "/api/bots", Value::Null)
                .await
                .0
        }
    };
    assert_eq!(list(again).await, StatusCode::UNAUTHORIZED);
    assert_eq!(list(guest.clone()).await, StatusCode::OK);
    ask(&app, &admin, Method::DELETE, "/api/discord", Value::Null).await;
    assert_eq!(list(guest).await, StatusCode::UNAUTHORIZED);
    assert_eq!(list(String::new()).await, StatusCode::UNAUTHORIZED);
}

#[tokio::test(flavor = "multi_thread")]
async fn guests_only_reach_their_own_servers() {
    let discord = fake::start(1, 3, 5).await;
    let api = Some(discord.url.clone());
    let manager = Manager::new(Arc::new(DiscordConnector { api }));
    visit(Bots::from(manager), discord).await;
}

struct Folder(std::path::PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn guests_only_reach_their_own_servers_in_other_processes() {
    let folder = std::env::temp_dir().join(format!("discord-bmi-gast-{}", std::process::id()));
    std::fs::create_dir(&folder).unwrap();
    let folder = Folder(folder);
    let discord = fake::start(1, 3, 5).await;
    let program = env!("CARGO_BIN_EXE_bot-manager").into();
    let file = folder.0.join("discord-bmi.db");
    let fleet = Fleet::start(file, 2, program, Some(discord.url.clone()));
    let fleet = fleet.await.unwrap();
    visit(Bots::from(fleet.clone()), discord).await;
    fleet.close().await;
}
