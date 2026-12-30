//! Anmeldungen bei YouTube im eigenen Konto: wem sie gehören und wo sie gelten.
//!
//! Ein eigenes Testprogramm, weil der Musikordner für den ganzen Prozess gilt.

mod common;

use std::{path::Path, sync::Arc};

use axum::{
    http::{Method, StatusCode},
    Router,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use bot_manager::manager::{Connector, Exit, Session, Status};
use common::{ask, execute, invite, set_up, until, Folder, Machine};
use futures::{future::BoxFuture, FutureExt};
use ring::{
    aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM},
    agreement::{agree_ephemeral, EphemeralPrivateKey, UnparsedPublicKey, ECDH_P256},
    hkdf::{Salt, HKDF_SHA256},
    rand::{SecureRandom, SystemRandom},
};
use serde_json::{json, Value};

/// Geht online und ist auf einem Server.
struct OnServer;

impl Connector for OnServer {
    fn run(&self, session: Session) -> BoxFuture<'static, Exit> {
        async move {
            session.identify(1);
            session.update(|live| {
                live.status = Status::Online;
                live.guild_available(5, "Fünf".into());
            });
            session.cancelled().await;
            Exit::Retry("Gestoppt".into())
        }
        .boxed()
    }
}

/// Dasselbe wie `encryptUpload` in `web/upload.js`.
fn seal(challenge: &Value, file: &str) -> Value {
    let raw = |name: &str| {
        let text = challenge[name].as_str().unwrap();
        URL_SAFE_NO_PAD.decode(text).unwrap()
    };
    let random = SystemRandom::new();
    let (id, server) = (raw("id"), raw("key"));
    let secret = EphemeralPrivateKey::generate(&ECDH_P256, &random).unwrap();
    let public = secret.compute_public_key().unwrap();
    let label = b"discord-bmi upload v1".as_slice();
    let bound = [label, &id, &server, public.as_ref()].concat();
    let server = UnparsedPublicKey::new(&ECDH_P256, server);
    let key = agree_ephemeral(secret, &server, |shared| {
        let secret = Salt::new(HKDF_SHA256, &id).extract(shared);
        let info = [bound.as_slice()];
        LessSafeKey::new(UnboundKey::from(
            secret.expand(&info, &AES_256_GCM).unwrap(),
        ))
    });
    let mut iv = [0; 12];
    random.fill(&mut iv).unwrap();
    let mut data = file.as_bytes().to_vec();
    let nonce = Nonce::assume_unique_for_key(iv);
    key.unwrap()
        .seal_in_place_append_tag(nonce, Aad::from(&bound), &mut data)
        .unwrap();
    json!({
        "version": 1,
        "id": challenge["id"],
        "key": URL_SAFE_NO_PAD.encode(public),
        "iv": URL_SAFE_NO_PAD.encode(iv),
        "data": URL_SAFE_NO_PAD.encode(data),
    })
}

/// Ohne `LOGIN_INFO`: Dann fragt auch eine Prüfung niemanden im Internet.
fn file(value: &str) -> String {
    format!(".example.org\tTRUE\t/\tTRUE\t1893456000\tTEST\t{value}")
}

/// Jemand an einem Gerät. `ask` prüft nebenbei, dass nie „GEHEIM“ in einer Antwort steht.
struct Person<'a>(&'a Router, &'a str);

impl Person<'_> {
    async fn ask(&self, method: Method, path: &str, body: Option<Value>) -> (StatusCode, Value) {
        ask(self.0, self.1, method, path, body).await
    }

    async fn upload(&self, path: &str, name: Option<&str>, text: &str) -> (StatusCode, Value) {
        let (status, key) = self.ask(Method::POST, path, Some(json!({}))).await;
        if status != StatusCode::OK {
            return (status, key);
        }
        let mut body = json!({ "file": seal(&key, text) });
        if let Some(name) = name {
            body["name"] = json!(name);
        }
        self.ask(Method::PUT, path, Some(body)).await
    }

    async fn place(&self, login: &str, bot: Value, server: Value, on: bool) -> StatusCode {
        let path = format!("/api/logins/{login}/places");
        let body = json!({ "bot": bot, "server": server, "on": on });
        self.ask(Method::PUT, &path, Some(body)).await.0
    }

    async fn all(&self) -> Value {
        let (status, all) = self.ask(Method::GET, "/api/logins", None).await;
        assert_eq!(status, StatusCode::OK, "{all}");
        all
    }
}

/// Nichts darin steht lesbar auf der Platte.
fn is_sealed(dir: &Path) -> bool {
    std::fs::read_dir(dir).unwrap().flatten().all(|entry| {
        let path = entry.path();
        match path.is_dir() {
            true => is_sealed(&path),
            false => !String::from_utf8_lossy(&std::fs::read(path).unwrap()).contains("GEHEIM"),
        }
    })
}

#[tokio::test]
async fn a_login_belongs_to_one_account_and_serves_its_bots() {
    let folder = Folder::new();
    let music = folder.0.join("music");
    std::env::set_var("DISCORD_BMI_MUSIC_DIR", &music);
    let machine = Machine::open(&folder.db(), Arc::new(OnServer)).await;
    let app = &machine.app;
    let admin = set_up(app, "Chef").await;
    let names = ["Anna".to_owned(), "Bert".to_owned()];
    let cookies = invite(app, &admin, &[], &names).await;
    execute(
        &folder.db(),
        "UPDATE accounts SET bots = 2 WHERE name = 'Anna'",
    );
    let (chief, anna, bert) = (
        Person(app, &admin),
        Person(app, &cookies[0]),
        Person(app, &cookies[1]),
    );
    let new = json!({"name": "Nova", "modules": ["music"], "token": common::token(1)});
    let (status, bot) = anna.ask(Method::POST, "/api/bots", Some(new)).await;
    assert_eq!(status, StatusCode::CREATED, "{bot}");
    let id = bot["id"].as_str().unwrap().to_owned();
    let start = format!("/api/bots/{id}/start");
    anna.ask(Method::POST, &start, None).await;
    let known = || machine.manager.list().iter().any(|b| !b.servers.is_empty());
    until("Der Server des Bots", known).await;
    let empty = json!({ "logins": [], "places": [] });
    assert_eq!(anna.all().await, empty);

    // Hochladen: nur verschlüsselt, mit Namen und gültiger Datei.
    let mail = "musik@example.org";
    let (status, _) = anna
        .ask(
            Method::PUT,
            "/api/logins",
            Some(json!({"name": mail, "file": file("x")})),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    for (name, text) in [(" ", file("x")), (mail, "kaputt".into())] {
        let (status, _) = anna.upload("/api/logins", Some(name), &text).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    assert_eq!(anna.all().await, empty);
    let (status, made) = anna
        .upload("/api/logins", Some(mail), &file("GEHEIM-1"))
        .await;
    assert_eq!(status, StatusCode::OK, "{made}");
    let login = made["id"].as_str().unwrap();
    let own = format!("/api/logins/{login}");

    // Niemand sonst sieht sie oder kommt heran, auch kein Admin.
    for other in [&bert, &chief] {
        assert_eq!(other.all().await["logins"], json!([]));
        let rename = Some(json!({"name": "Meins"}));
        for (method, path, body) in [
            (Method::POST, own.clone(), Some(json!({}))),
            (Method::PUT, own.clone(), rename),
            (Method::DELETE, own.clone(), None),
            (Method::POST, format!("{own}/test"), None),
        ] {
            let (status, _) = other.ask(method.clone(), &path, body).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{method} {path}");
        }
        let status = other.place(login, json!(null), json!(null), false).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }
    let stolen = chief.place(login, json!(id), json!(null), true).await;
    assert_eq!(stolen, StatusCode::NOT_FOUND);

    // Zuweisen: nur eigenen Bots und bekannten Servern, allen Bots nur als Admin.
    let everywhere = anna.place(login, json!(null), json!(null), true).await;
    assert_eq!(everywhere, StatusCode::FORBIDDEN);
    for (bot, server) in [
        (json!(id), json!("6")),
        (json!(id), json!("x")),
        (json!(null), json!("5")),
        (json!("../x"), json!(null)),
        (json!(id.to_uppercase()), json!(null)),
        (json!("00000000-0000-0000-0000-000000000001"), json!(null)),
    ] {
        let status = anna.place(login, bot.clone(), server.clone(), true).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{bot} {server}");
    }
    let (_, foreign) = bert
        .upload("/api/logins", Some("Bert"), &file("GEHEIM-2"))
        .await;
    let foreign = foreign["id"].as_str().unwrap();
    let denied = bert.place(foreign, json!(id), json!(null), true).await;
    assert_eq!(denied, StatusCode::NOT_FOUND, "Bert hat keinen Bot");
    for server in [json!(null), json!("5")] {
        let status = anna.place(login, json!(id), server, true).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
    }
    let all = anna.all().await;
    assert_eq!(all["logins"][0]["name"], mail);
    assert_eq!(all["logins"][0]["used"].as_array().unwrap().len(), 2);
    let places = all["places"].as_array().unwrap();
    assert!(places.len() == 2 && places.iter().all(|place| place["login"] == login));
    assert_eq!(bert.all().await["places"], json!([]));

    // Wer den Bot auch verwaltet, sieht nur, dass eine fremde gilt.
    let scope = format!("/api/bots/{id}/servers/5/music/cookies");
    let (_, status) = anna.ask(Method::GET, &scope, None).await;
    assert_eq!(
        (&status["login"], &status["source"]),
        (&json!(login), &json!("server"))
    );
    let (_, status) = chief.ask(Method::GET, &scope, None).await;
    assert_eq!(status["foreign"], true);
    assert!(!status.to_string().contains(login) && !status.to_string().contains(mail));
    let places = chief.all().await["places"].to_string();
    assert!(
        places.contains("foreign") && !places.contains(login),
        "{places}"
    );

    // Eine Prüfung ohne YouTube-Anmeldung in der Datei fragt nirgends nach.
    for path in [format!("{own}/test"), format!("{scope}/test")] {
        let (status, found) = anna.ask(Method::POST, &path, None).await;
        assert_eq!(
            (status, found),
            (StatusCode::OK, json!({"result": "missing"}))
        );
    }

    // Umbenennen und ersetzen gelten sofort überall.
    let (status, _) = anna.ask(Method::PUT, &own, Some(json!({}))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = anna
        .upload(&own, Some("Neuer Name"), &file("GEHEIM-3"))
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(anna.all().await["logins"][0]["name"], "Neuer Name");
    assert!(is_sealed(&music));

    // Am Server entfernen lässt die Anmeldung im Konto und beim Bot.
    let (_, status) = chief.ask(Method::DELETE, &scope, None).await;
    assert_eq!(
        (&status["saved"], &status["source"]),
        (&json!(null), &json!("bot"))
    );
    assert_eq!(
        anna.all().await["logins"][0]["used"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // Ohne Recht am Bot kann sie niemand neu zuweisen, zurücknehmen aber schon.
    execute(&folder.db(), "DELETE FROM rights");
    let again = anna.place(login, json!(id), json!("5"), true).await;
    assert_eq!(again, StatusCode::NOT_FOUND);
    assert_eq!(anna.all().await["places"], json!([]));
    let back = anna.place(login, json!(id), json!(null), false).await;
    assert_eq!(back, StatusCode::NO_CONTENT);
    assert_eq!(anna.all().await["logins"][0]["used"], json!([]));

    // Im Verlauf steht der Bot, aber nie der Name der Anmeldung.
    let (_, history) = chief.ask(Method::GET, "/api/history", None).await;
    let text = history.to_string();
    assert!(text.contains("YouTube-Anmeldung zugewiesen") && text.contains("Nova"));
    assert!(!text.contains(mail) && !text.contains("Neuer Name"));

    // Die eigene Auskunft nennt sie. Mit dem Konto verschwindet alles.
    let (_, me) = bert.ask(Method::GET, "/api/me", None).await;
    assert_eq!(me["youtube_anmeldungen"][0]["name"], "Bert");
    let (_, mine) = chief
        .upload("/api/logins", Some("Chef"), &file("GEHEIM-4"))
        .await;
    let mine = mine["id"].as_str().unwrap();
    let everywhere = chief.place(mine, json!(null), json!(null), true).await;
    assert_eq!(everywhere, StatusCode::NO_CONTENT);
    let logins = || std::fs::read_dir(music.join(".logins")).unwrap().count();
    assert_eq!(logins(), 3);
    let (status, _) = bert.ask(Method::DELETE, "/api/me", None).await;
    assert_eq!((status, logins()), (StatusCode::NO_CONTENT, 2));
    let (_, users) = chief.ask(Method::GET, "/api/users", None).await;
    let users = users["users"].as_array().unwrap();
    let user = users.iter().find(|user| user["name"] == "Anna").unwrap();
    let path = format!("/api/users/{}", user["id"].as_str().unwrap());
    let (status, _) = chief.ask(Method::DELETE, &path, None).await;
    assert_eq!((status, logins()), (StatusCode::NO_CONTENT, 1));
    let (status, _) = chief
        .ask(Method::DELETE, &format!("/api/logins/{mine}"), None)
        .await;
    assert_eq!((status, logins()), (StatusCode::NO_CONTENT, 0));
    let (_, global) = chief.ask(Method::GET, "/api/music/cookies", None).await;
    assert_eq!(global, json!({ "saved": null }));
    machine.close().await;
}
