use std::sync::Mutex;

use axum::{
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode, Uri},
    routing::put,
    Router,
};
use rusqlite::Connection;

use super::*;
use crate::manager::lock;

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("discord-bmi-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    /// Eine Datenbank mit mehr Inhalt, als in ein Stueck passt.
    fn db(&self) -> PathBuf {
        let file = self.0.join("bots.db");
        let db = Connection::open(&file).unwrap();
        db.execute_batch(
            "CREATE TABLE t (x TEXT NOT NULL) STRICT;
             INSERT INTO t VALUES ('GEHEIM'), (hex(randomblob(100000)));",
        )
        .unwrap();
        file
    }

    fn names(&self) -> Vec<String> {
        let all = fs::read_dir(&self.0).unwrap();
        let mut all: Vec<_> = all
            .map(|f| f.unwrap().file_name().into_string().unwrap())
            .collect();
        all.sort();
        all
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn everything_comes_back_and_nothing_is_readable() {
    let dir = Folder::new();
    let (file, packed) = (dir.db(), dir.0.join("a.bmi"));
    let shown = new_key().unwrap();
    let key = read_key(&shown).unwrap();
    pack(&key, &file, &[7; 32], &packed).unwrap();
    let raw = fs::read(&packed).unwrap();
    assert!(!raw.windows(6).any(|w| w == b"GEHEIM") && !raw.windows(6).any(|w| w == b"SQLite"));
    assert_eq!(dir.names(), ["a.bmi", "bots.db"]);

    let target = dir.0.join("neu.db");
    // Klein geschrieben und ohne Striche ist es derselbe Schluessel.
    let typed = format!(" {}\r\n", shown.replace('-', " ").to_lowercase());
    assert_eq!(unpack(&typed, &packed, &target).unwrap(), Some(vec![7; 32]));
    let db = Connection::open(&target).unwrap();
    let x: String = db
        .query_row("SELECT x FROM t LIMIT 1", [], |r| r.get(0))
        .unwrap();
    assert_eq!(x, "GEHEIM");
    drop(db);
    // Eine vorhandene Datenbank wird nie ueberschrieben, auch Reste stoeren.
    assert!(unpack(&typed, &packed, &target).is_err());
    fs::remove_file(&target).unwrap();
    fs::write(dir.0.join("neu.db-wal"), "x").unwrap();
    assert!(unpack(&typed, &packed, &target).is_err());
}

#[test]
fn changed_or_foreign_files_are_refused_and_leave_nothing_behind() {
    let dir = Folder::new();
    let (file, packed) = (dir.db(), dir.0.join("a.bmi"));
    let shown = new_key().unwrap();
    pack(&read_key(&shown).unwrap(), &file, &[], &packed).unwrap();
    let good = fs::read(&packed).unwrap();
    let target = dir.0.join("neu.db");
    let refused = |bytes: &[u8], key: &str| {
        fs::write(&packed, bytes).unwrap();
        assert!(unpack(key, &packed, &target).is_err());
        assert_eq!(dir.names(), ["a.bmi", "bots.db"]);
    };
    refused(&good, &new_key().unwrap());
    refused(&good, "zu kurz");
    refused(b"etwas anderes", &shown);
    refused(&good[..good.len() - 1], &shown);
    // Ein ganzes Stueck fehlt am Ende.
    refused(&good[..48 + 2 * (CHUNK + TAG)], &shown);
    let mut swapped = good.clone();
    let (first, second) = (48, 48 + CHUNK + TAG);
    for i in 0..CHUNK + TAG {
        swapped.swap(first + i, second + i);
    }
    refused(&swapped, &shown);
    for at in [0, 20, 60, good.len() - 1] {
        let mut bent = good.clone();
        bent[at] ^= 1;
        refused(&bent, &shown);
    }
    fs::write(&packed, &good).unwrap();
    assert_eq!(unpack(&shown, &packed, &target).unwrap(), None);
}

#[test]
fn any_length_survives() {
    for length in [0, 1, CHUNK - 1, CHUNK, CHUNK + 1, 2 * CHUNK] {
        let data = vec![5; length];
        let (mut sealed, mut open) = (vec![], vec![]);
        encrypt(b"key", &data[..], &mut sealed).unwrap();
        decrypt(b"key", &sealed[..], &mut open).unwrap();
        assert!(open == data, "{length}");
    }
}

#[test]
fn files_are_named_after_the_day_of_the_month() {
    // 31. Dezember 2026, 23:30 Uhr UTC ist in Berlin schon der 1. Januar.
    assert_eq!(file_name(1_798_759_800), "discord-bmi-01.bmi");
    assert_eq!(file_name(1_798_759_800 - 7200), "discord-bmi-31.bmi");
}

#[derive(Default)]
struct Cloud {
    status: Mutex<u16>,
    got: Mutex<Vec<(String, String, Bytes)>>,
}

async fn cloud() -> (String, Arc<Cloud>) {
    let cloud = Arc::new(Cloud::default());
    *lock(&cloud.status) = 201;
    let take = |State(c): State<Arc<Cloud>>, uri: Uri, h: HeaderMap, body: Bytes| async move {
        let auth = h
            .get("authorization")
            .map(|v| v.to_str().unwrap().to_owned());
        lock(&c.got).push((uri.path().into(), auth.unwrap_or_default(), body));
        StatusCode::from_u16(*lock(&c.status)).unwrap()
    };
    let app = Router::new()
        .route("/{*path}", put(take))
        .layer(axum::extract::DefaultBodyLimit::disable())
        .with_state(cloud.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/dav/", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    (url, cloud)
}

fn place(dir: &Folder, folder: Option<PathBuf>) -> Offsite {
    Offsite {
        auth: Arc::new(Auth::in_memory()),
        file: dir.db(),
        folder,
        https: false,
        busy: Default::default(),
    }
}

fn new(url: &str, password: Option<&str>) -> New {
    New {
        url: url.into(),
        user: "bmi".into(),
        password: password.map(Into::into),
    }
}

#[tokio::test]
async fn the_cloud_gets_only_encrypted_files() {
    let dir = Folder::new();
    let (url, cloud) = cloud().await;
    let own = place(&dir, None);
    assert_eq!(own.age().await, Ok(None));
    // Ein falsches Passwort faellt schon beim Einrichten auf, gespeichert wird dann nichts.
    *lock(&cloud.status) = 401;
    assert!(own.set_up(new(&url, Some("falsch"))).await.is_err());
    assert!(!own.view().await.unwrap().on);
    *lock(&cloud.status) = 201;
    let key = own
        .set_up(new(&url, Some("geheim")))
        .await
        .unwrap()
        .unwrap();
    // Den Schluessel gibt es nur einmal, und ohne neues Passwort bleibt das alte.
    assert_eq!(own.set_up(new(&url, None)).await, Ok(None));
    own.run_now().await.unwrap();

    let got = lock(&cloud.got).clone();
    assert_eq!(got.len(), 4);
    let (path, auth, body) = got.last().unwrap();
    assert!(path.starts_with("/dav/discord-bmi-") && path.ends_with(".bmi"));
    assert_eq!(auth, "Basic Ym1pOmdlaGVpbQ==");
    let packed = dir.0.join("x.bmi");
    fs::write(&packed, body).unwrap();
    unpack(&key, &packed, &dir.0.join("neu.db")).unwrap();
    assert_eq!(dir.names(), ["bots.db", "neu.db", "x.bmi"]);

    let view = serde_json::to_string(&own.view().await.unwrap()).unwrap();
    assert!(!view.contains("geheim") && !view.contains(&key));
    let saved = serde_json::to_string(&own.saved().await.unwrap()).unwrap();
    assert!(!saved.contains("geheim") && !saved.contains(&key));
    assert!(own.age().await.unwrap().unwrap() < 60);
    own.stop().await.unwrap();
    assert!(!own.view().await.unwrap().on);
}

#[tokio::test]
async fn a_new_address_never_gets_the_old_password() {
    let dir = Folder::new();
    let (url, cloud) = cloud().await;
    let own = place(&dir, None);
    own.set_up(new(&url, Some("geheim"))).await.unwrap();
    own.set_up(new(&format!("{url}anders"), None))
        .await
        .unwrap();
    let auth = lock(&cloud.got).last().unwrap().1.clone();
    assert_eq!(auth, "Basic Ym1pOg==");
}

#[tokio::test]
async fn bad_addresses_are_refused() {
    let dir = Folder::new();
    let mut own = place(&dir, None);
    own.https = true;
    for bad in [
        "",
        "http://cloud.example.org/x",
        "https://a:b@cloud.example.org/x",
        "https://cloud.example.org/x?a=b",
        "ftp://x",
        "quatsch",
    ] {
        assert!(own.set_up(new(bad, None)).await.is_err(), "{bad}");
    }
}

#[tokio::test]
async fn a_folder_works_alone_and_failures_are_kept() {
    let dir = Folder::new();
    let folder = dir.0.join("platte");
    fs::create_dir(&folder).unwrap();
    let own = place(&dir, Some(folder.clone()));
    own.set_up(new("", None)).await.unwrap();
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);

    let now = kit::now();
    // Heute ist schon gesichert.
    fs::remove_dir_all(&folder).unwrap();
    own.look(now).await.unwrap();
    assert_eq!(own.view().await.unwrap().error, None);
    assert!(own.look(now + DAY).await.is_err());
    let view = own.view().await.unwrap();
    assert!(view.error.unwrap().contains("Ordner") && view.done.is_some());
    fs::create_dir(&folder).unwrap();
    own.look(now + DAY).await.unwrap();
    // Nach einem Fehlschlag erst nach einer Pause wieder.
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
    own.look(now + DAY + RETRY + 60).await.unwrap();
    assert_eq!(own.view().await.unwrap().error, None);
}
