//! Der Server ist weg, uebrig ist nur eine Sicherung: Eine frische Installation muss damit
//! wieder genau dort stehen, wo die alte aufgehoert hat.

mod common;

use std::{
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::Arc,
};

use axum::http::{Method, StatusCode};
use bot_manager::{
    auth::Auth,
    offsite::{New, Offsite},
    state::{self, Db},
};
use common::{ask, dump, old, online, shape, sign_in, until, version, Fake, Folder, Machine};
use serde_json::{json, Value};

/// Ruft das echte Programm auf, wie es in der Anleitung steht. Es oeffnet dabei keinen Port.
fn restore(target: &Path, backup: &Path, key: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_bot-manager"))
        .arg("wiederherstellen")
        .arg(backup)
        .current_dir(target.parent().unwrap())
        .env("DISCORD_BMI_STATE", target)
        .env_remove("DISCORD_BMI_KEY_FILE")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    writeln!(input, "{key}").unwrap();
    drop(input);
    child.wait_with_output().unwrap()
}

/// Was das Programm gesagt hat, fuer die Meldung eines gescheiterten Tests.
fn said(output: &Output) -> String {
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    text(&output.stdout) + &text(&output.stderr)
}

/// Die einzige Datei in diesem Ordner, auf die das passt.
fn single(folder: &Path, fits: impl Fn(&str) -> bool) -> PathBuf {
    let all = std::fs::read_dir(folder).unwrap();
    let all = all.map(|entry| entry.unwrap().path());
    let all: Vec<_> = all
        .filter(|path| fits(&path.file_name().unwrap().to_string_lossy()))
        .collect();
    assert_eq!(all.len(), 1, "{all:?}");
    all.into_iter().next().unwrap()
}

/// Alles, was die alte Installation konnte, kann auch die neue.
async fn assert_works(file: &Path) {
    let fake = Arc::new(Fake::default());
    let machine = Machine::open(file, fake.clone()).await;
    until("Nova", || online(&machine.manager) == 1).await;
    assert_eq!(*fake.tokens.lock().unwrap(), [old::TOKEN]);

    let app = &machine.app;
    let bot = format!("/api/bots/{}", old::NOVA);
    let chief = sign_in(app, "Chef").await;
    let (_, bots) = ask(app, &chief, Method::GET, "/api/bots", None).await;
    let names: Vec<_> = bots
        .as_array()
        .unwrap()
        .iter()
        .map(|b| &b["name"])
        .collect();
    assert_eq!(names, ["Nova", "Entwurf"]);
    assert_eq!(
        (&bots[0]["rules"], &bots[0]["has_token"]),
        (&json!("Nett sein"), &json!(true))
    );

    let (_, rights) = ask(app, &chief, Method::GET, &format!("{bot}/rights"), None).await;
    for (name, level) in [("Anna", "view"), ("Bert", "edit")] {
        let own = json!({"name": name, "level": level});
        assert!(rights.as_array().unwrap().contains(&own), "{rights}");
    }
    let (_, log) = ask(app, &chief, Method::GET, &format!("{bot}/log"), None).await;
    assert!(log.to_string().contains("/ping"), "{log}");
    let (_, history) = ask(app, &chief, Method::GET, &format!("{bot}/configs"), None).await;
    let numbers = history["revisions"].as_array().unwrap().iter();
    let numbers: Vec<_> = numbers.map(|own| own["number"].as_u64().unwrap()).collect();
    assert_eq!(numbers, [2, 1]);
    let (_, texts) = ask(app, &chief, Method::GET, "/api/legal", None).await;
    assert_eq!(texts["imprint"], "Muster");

    for (name, allowed) in [("Anna", StatusCode::FORBIDDEN), ("Bert", StatusCode::OK)] {
        let cookie = sign_in(app, name).await;
        let new = json!({"name": "Nova", "modules": ["ping", "levels"], "rules": "Neu"});
        let (status, _) = ask(app, &cookie, Method::PUT, &bot, Some(new)).await;
        assert_eq!(status, allowed, "{name}");
    }
    machine.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fresh_installation_takes_over_everything_from_the_encrypted_backup() {
    let (before, place) = (Folder::new(), Folder::new());
    let file = before.db();
    old::build(&file, old::LATEST);

    // Eingerichtet wird die Sicherung im Dashboard, im laufenden Betrieb.
    let machine = Machine::open(&file, Arc::new(Fake::default())).await;
    until("Nova", || online(&machine.manager) == 1).await;
    let app = &machine.app;
    let folder = Some(place.0.clone());
    let offsite = Offsite::new(machine.access.auth.clone(), file.clone(), folder);
    assert!(machine.access.offsite.set(offsite).is_ok());
    let chief = sign_in(app, "Chef").await;
    let (_, view) = ask(app, &chief, Method::GET, "/api/offsite", None).await;
    assert_eq!(
        (&view["on"], &view["folder"]),
        (&json!(false), &json!(true))
    );
    assert!(machine.manager.save().await);
    machine.manager.save_journals(true).await;
    let expected = dump(&file);
    let body = Some(json!({"url": "", "user": ""}));
    let (status, made): (_, Value) = ask(app, &chief, Method::PUT, "/api/offsite", body).await;
    assert_eq!(status, StatusCode::OK, "{made}");
    let key = made["key"].as_str().unwrap().to_owned();
    // Den Schluessel gibt es nur dieses eine Mal.
    let (_, view) = ask(app, &chief, Method::GET, "/api/offsite", None).await;
    assert!(view["on"] == true && !view.to_string().contains(&key));
    machine.close().await;
    let backup = single(&place.0, |name| name.ends_with(".bmi"));
    drop(before);

    let new = Folder::new();
    let output = restore(&new.db(), &backup, &key);
    assert!(output.status.success(), "{}", said(&output));
    assert_eq!(dump(&new.db()), expected);
    // Unter Windows schuetzt das Benutzerkonto die Tokens, dort gibt es keine Schluesseldatei.
    if cfg!(not(windows)) {
        let own = std::fs::read(new.0.join("discord-bmi.key")).unwrap();
        assert_eq!(own, std::fs::read(state::key_path()).unwrap());
    }

    // Ein zweiter Versuch ueberschreibt nichts.
    let again = restore(&new.db(), &backup, &key);
    assert!(!again.status.success(), "{}", said(&again));
    assert_eq!(dump(&new.db()), expected);

    assert_works(&new.db()).await;
}

#[tokio::test]
async fn a_wrong_key_or_a_damaged_backup_leaves_nothing_behind() {
    let (before, place) = (Folder::new(), Folder::new());
    old::build(&before.db(), old::LATEST);
    let (backup, key) = pack(&before.db(), &place.0).await;
    let whole = std::fs::read(&backup).unwrap();
    let half = place.0.join("halb.bmi");
    std::fs::write(&half, &whole[..whole.len() / 2]).unwrap();
    let foreign = place.0.join("fremd.bmi");
    std::fs::write(&foreign, "nur ein Text").unwrap();

    let new = Folder::new();
    let key = key.as_str();
    let other = ["AAAA"; 8].join("-");
    for (from, key) in [
        (&backup, other.as_str()),
        (&backup, "zu kurz"),
        (&half, key),
        (&foreign, key),
        (&place.0.join("gibt-es-nicht.bmi"), key),
    ] {
        let output = restore(&new.db(), from, key);
        assert!(!output.status.success(), "{from:?}: {}", said(&output));
        assert_eq!(std::fs::read_dir(&new.0).unwrap().count(), 0, "{from:?}");
    }
    // Danach klappt es mit dem richtigen trotzdem, auch klein und ohne Striche geschrieben.
    let plain = key.replace('-', "").to_lowercase();
    let output = restore(&new.db(), &backup, &plain);
    assert!(output.status.success(), "{}", said(&output));
    assert_eq!(dump(&new.db()), dump(&before.db()));
}

/// Verschluesselt eine geschlossene Datenbank und liefert die Datei und ihren Schluessel.
async fn pack(file: &Path, folder: &Path) -> (PathBuf, String) {
    let auth = Arc::new(Auth::in_memory());
    let offsite = Offsite::new(auth, file.to_path_buf(), Some(folder.to_path_buf()));
    let new = New {
        url: String::new(),
        user: String::new(),
        password: None,
    };
    let key = offsite.set_up(new).await.unwrap().unwrap();
    (single(folder, |name| name.ends_with(".bmi")), key)
}

/// Die Sicherung ist aelter als das frisch installierte Programm.
#[tokio::test(flavor = "multi_thread")]
async fn a_backup_of_an_older_version_is_restored_and_then_upgraded() {
    let (before, place, new) = (Folder::new(), Folder::new(), Folder::new());
    old::build(&before.db(), 9);
    let (backup, key) = pack(&before.db(), &place.0).await;

    let output = restore(&new.db(), &backup, &key);
    assert!(output.status.success(), "{}", said(&output));
    // Das Zurueckholen selbst baut noch nichts um.
    assert_eq!(version(&new.db()), 9);
    assert_eq!(dump(&new.db()), dump(&before.db()));

    let empty = Folder::new();
    drop(Db::open(&empty.db()).unwrap());
    let (_, loaded) = Db::open(&new.db()).unwrap();
    assert_eq!(loaded.len(), 2);
    assert_eq!(shape(&new.db()), shape(&empty.db()));
    assert_eq!(dump(&new.kept()), dump(&before.db()));
}

/// Die taegliche Sicherung liegt unverschluesselt neben der Datenbank und ist fuer sich allein
/// vollstaendig.
#[tokio::test(flavor = "multi_thread")]
async fn the_daily_copy_alone_is_a_complete_installation() {
    let (before, new) = (Folder::new(), Folder::new());
    old::build(&before.db(), old::LATEST);
    let (db, _) = Db::open(&before.db()).unwrap();
    db.back_up(1_800_000_000).unwrap();
    drop(db);
    let expected = dump(&before.db());

    let copy = single(&before.0.join("backups"), |name| {
        name.ends_with(".db") && !name.contains("vor-update")
    });
    std::fs::copy(copy, new.db()).unwrap();
    drop(before);
    assert_eq!(dump(&new.db()), expected);
    assert_works(&new.db()).await;
}
