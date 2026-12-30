//! Updates von jeder frueheren Version und der Weg zurueck, mit Datenbanken im echten alten
//! Aufbau, siehe `common/old.rs`.

mod common;

use std::sync::Arc;

use axum::http::{Method, StatusCode};
use bot_manager::state::{self, Db};
use common::{
    ask, dump, enter, execute, old, online, only, put_aside, set_up, shape, sign_in, until,
    version, Dump, Fake, Folder, Machine,
};
use serde_json::{json, Value};

/// Eine neue, leere Datenbank dieses Programms: ihr Aufbau und ihre Fassung.
fn fresh() -> (std::collections::BTreeMap<String, String>, i64) {
    let folder = Folder::new();
    drop(Db::open(&folder.db()).unwrap());
    (shape(&folder.db()), version(&folder.db()))
}

/// Jede alte Zeile muss noch da sein, neue Spalten zaehlen nicht mit.
fn assert_kept(before: &Dump, folder: &Folder, old: i64) {
    let after = dump(&folder.db());
    for (table, was) in before {
        match (table.as_str(), old) {
            // Aus dem einen Passwort wurde das Konto `admin`.
            ("login", _) => {
                assert!(!after.contains_key("login"));
                let hash = only(&folder.db(), "accounts", &["hash".into()]);
                assert_eq!(hash, only_of(was, "hash"));
            }
            // Wie lange ein Geraet unbenutzt war, weiss erst Fassung 6.
            ("sessions", ..6) => assert!(after["sessions"].rows.is_empty()),
            _ => {
                let now = only(&folder.db(), table, &was.columns);
                assert_eq!(now, was.rows, "{table} aus Fassung {old}");
            }
        }
    }
}

/// Eine Spalte aus einer Tabelle mit genau einer Zeile `[eins, wert]`.
fn only_of(table: &common::Table, column: &str) -> Vec<String> {
    assert_eq!(table.columns, ["one", column]);
    let cut = |row: &String| format!("[{}", row.split_once(", ").unwrap().1);
    table.rows.iter().map(cut).collect()
}

#[test]
fn every_old_version_upgrades_without_losing_a_row() {
    let (expected, newest) = fresh();
    assert!(newest >= old::LATEST);
    for old in 1..=old::LATEST {
        let folder = Folder::new();
        let file = folder.db();
        old::build(&file, old);
        let before = dump(&file);

        let (db, loaded) = Db::open(&file).unwrap();
        let names: Vec<_> = loaded.iter().map(|(bot, _)| bot.name.as_str()).collect();
        assert_eq!(names, ["Nova", "Entwurf"], "Fassung {old}");
        drop(db);
        assert_eq!(version(&file), newest);
        assert_eq!(shape(&file), expected, "Aufbau nach Fassung {old}");
        assert_kept(&before, &folder, old);

        // Der Weg zurueck liegt bereit, und zwar mit genau dem alten Stand.
        match old < newest {
            true => {
                assert_eq!(version(&folder.kept()), old);
                assert_eq!(dump(&folder.kept()), before, "Kopie von Fassung {old}");
            }
            false => assert!(!folder.kept().exists()),
        }

        // Der naechste Start hat nichts mehr umzubauen.
        let after = dump(&file);
        drop(Db::open(&file).unwrap());
        assert_eq!(dump(&file), after, "zweiter Start nach Fassung {old}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn people_and_bots_carry_on_after_an_upgrade_and_after_going_back() {
    let (_, newest) = fresh();
    for old in 1..=old::LATEST {
        let folder = Folder::new();
        let file = folder.db();
        old::build(&file, old);
        let before = dump(&file);

        // Was vorher lief, laeuft wieder, mit seinem Token.
        let fake = Arc::new(Fake::default());
        let machine = Machine::open(&file, fake.clone()).await;
        until("Nova", || online(&machine.manager) == 1).await;
        assert_eq!(*fake.tokens.lock().unwrap(), [old::TOKEN]);

        let app = &machine.app;
        let chief = match old {
            1 => set_up(app, "Chef").await,
            2 => sign_in(app, "admin").await,
            _ => sign_in(app, "Chef").await,
        };
        if old >= 3 {
            check_rights(&machine, old).await;
        }
        let body = Some(json!({"name": "Später", "modules": ["ping"], "rules": ""}));
        let (status, made) = ask(app, &chief, Method::POST, "/api/bots", body).await;
        assert_eq!(status, StatusCode::CREATED, "Fassung {old}: {made}");
        machine.close().await;

        // Auch nach dem ersten Speichern sind die Daten der Mitglieder noch da.
        let columns = ["guild", "field", "key", "value"].map(str::to_owned);
        let data = only(&file, "data", &columns).join("\n");
        for own in [r#"\"xp\":10"#, r#"\"coins\":50"#, "Glückwunsch", "Taler"] {
            assert!(data.contains(own), "Fassung {old}: {own} fehlt in {data}");
        }
        if old >= 11 {
            let db = rusqlite::Connection::open(&file).unwrap();
            let raw: String = db
                .query_row(
                    "SELECT value FROM data WHERE module='music' AND guild=5 AND field=''",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            let saved: Value = serde_json::from_str(&raw).unwrap();
            let settings = &saved["settings"];
            if old == 11 {
                assert_eq!(settings["djs"], json!(["8"]));
            } else {
                assert_eq!(settings["djs"], json!(["8", "9"]));
                assert_eq!(settings["rights"]["stop"], "team");
            }
        }
        if old == newest {
            continue;
        }

        // Zurueck wie in der Anleitung: Datenbank beiseitelegen, Kopie an ihre Stelle. Die alte
        // Version findet dann genau das vor, was sie hinterlassen hat.
        put_aside(&file);
        std::fs::copy(folder.kept(), &file).unwrap();
        assert_eq!((version(&file), dump(&file)), (old, before));

        // Und von dort geht es auch wieder nach vorn.
        let (_, loaded) = Db::open(&file).unwrap();
        assert_eq!(version(&file), newest);
        assert!(loaded.iter().all(|(bot, _)| bot.name != "Später"));
    }
}

/// Anna darf Nova nur ansehen, Bert darf auch etwas aendern.
async fn check_rights(machine: &Machine, old: i64) {
    let app = &machine.app;
    let path = format!("/api/bots/{}", old::NOVA);
    for (name, level, allowed) in [
        ("Anna", "view", StatusCode::FORBIDDEN),
        ("Bert", "edit", StatusCode::OK),
    ] {
        // Seit Fassung 6 ueberstehen Geraete ein Update, davor muss sich jeder neu anmelden.
        let device = old::cookie(name);
        let known = ask(app, &device, Method::GET, "/api/me", None).await.0;
        let cookie = match old {
            ..6 => {
                assert_eq!(known, StatusCode::UNAUTHORIZED, "Fassung {old}: {name}");
                sign_in(app, name).await
            }
            _ => {
                assert_eq!(known, StatusCode::OK, "Fassung {old}: {name}");
                device
            }
        };
        let (_, bots) = ask(app, &cookie, Method::GET, "/api/bots", None).await;
        let seen: Vec<_> = bots.as_array().unwrap().iter().collect();
        assert_eq!(seen.len(), 1, "Fassung {old}: {name}");
        assert_eq!(
            (&seen[0]["name"], &seen[0]["level"]),
            (&json!("Nova"), &json!(level))
        );

        let new = json!({"name": "Nova", "modules": ["ping", "levels"], "rules": "Neu"});
        let (status, _) = ask(app, &cookie, Method::PUT, &path, Some(new)).await;
        assert_eq!(status, allowed, "Fassung {old}: {name}");
    }
    // Ohne Passwort kommt niemand hinein.
    let body = json!({"name": "Ohne Passwort", "password": common::PASSWORD});
    let (status, _) = ask(app, "", Method::POST, "/api/login", Some(body)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

/// Bricht der Umbau mittendrin ab, bleibt alles beim Alten, und danach geht es weiter.
#[test]
fn a_failed_upgrade_changes_nothing_and_can_be_repeated() {
    let folder = Folder::new();
    let file = folder.db();
    old::build(&file, 6);
    // `queues` kommt erst mit Fassung 10. Bis dahin sind schon viele Tabellen umgebaut.
    execute(&file, "CREATE TABLE queues (x TEXT)");
    let before = dump(&file);

    for _ in 0..2 {
        assert!(Db::open(&file).is_err());
        assert_eq!((version(&file), dump(&file)), (6, before.clone()));
    }
    // Die Datei selbst ist in Ordnung und wird deshalb nicht beiseitegelegt.
    let names = std::fs::read_dir(&folder.0).unwrap();
    let names: Vec<_> = names.map(|entry| entry.unwrap().file_name()).collect();
    let aside = |name: &std::ffi::OsString| name.to_string_lossy().contains(".defekt-");
    assert!(!names.iter().any(aside), "{names:?}");

    execute(&file, "DROP TABLE queues");
    drop(Db::open(&file).unwrap());
    assert_eq!((shape(&file), version(&file)), fresh());
}

/// Die alte Version ist abgestuerzt: Ihre letzten Aenderungen stehen nur in der Datei `-wal`.
#[test]
fn an_upgrade_after_a_crash_includes_the_last_changes() {
    let (before, folder) = (Folder::new(), Folder::new());
    old::build(&before.db(), 10);
    let running = state::connect(&before.db()).unwrap();
    let last = "UPDATE bots SET rules = 'kurz vor dem Absturz' WHERE name = 'Nova'";
    running.execute(last, []).unwrap();
    for end in ["", "-wal"] {
        let name = format!("discord-bmi.db{end}");
        std::fs::copy(before.0.join(&name), folder.0.join(&name)).unwrap();
    }
    drop(running);

    let (_, loaded) = Db::open(&folder.db()).unwrap();
    assert_eq!(loaded[0].0.rules, "kurz vor dem Absturz");
    let kept = dump(&folder.kept());
    let bots = kept["bots"].rows.join("\n");
    assert!(bots.contains("kurz vor dem Absturz"), "{bots}");
}

/// Wer das Passwort bis 0.6 gesetzt hat, kommt hinein, und danach ist es staerker gesichert.
#[tokio::test]
async fn old_passwords_work_and_are_stored_stronger_afterwards() {
    let folder = Folder::new();
    let file = folder.db();
    old::build(&file, 4);
    let hash = |name: &str| {
        let columns = ["name".to_owned(), "hash".to_owned()];
        let all = only(&file, "accounts", &columns).into_iter();
        let start = format!("[Text(\"{name}\")");
        all.filter(|row| row.starts_with(&start))
            .collect::<String>()
    };
    let (anna, bert) = (hash("Anna"), hash("Bert"));
    assert!(anna.contains("argon2id"));

    let machine = Machine::open(&file, Arc::new(Fake::default())).await;
    let wrong = json!({"name": "Anna", "password": "das falsche Passwort"});
    let (status, answer) = ask(&machine.app, "", Method::POST, "/api/login", Some(wrong)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{answer}");
    assert_eq!(hash("Anna"), anna);
    let right: Value = json!({"name": "Anna", "password": common::PASSWORD});
    enter(&machine.app, "/api/login", right).await;
    assert_ne!(hash("Anna"), anna);
    // Wer sich noch nicht angemeldet hat, behaelt sein altes.
    assert_eq!(hash("Bert"), bert);
    sign_in(&machine.app, "Anna").await;
    machine.close().await;
}
