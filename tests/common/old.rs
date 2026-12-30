//! Datenbanken, wie sie aeltere Versionen hinterlassen haben: derselbe Aufbau, dazu in jeder
//! Tabelle etwas, das ein Update nicht verlieren darf.

use std::{path::Path, time::SystemTime};

use argon2::password_hash::PasswordHasher;
use bot_manager::secret::Secret;
use rusqlite::Connection;
use sha2::{Digest, Sha256};

use super::PASSWORD;

const SCHEMAS: &str = include_str!("schemas.sql");
/// Die neueste Fassung in `schemas.sql`.
pub const LATEST: i64 = 12;
const END: i64 = i64::MAX;

/// Stueck aus `schemas.sql`, erste und letzte Fassung, die es hat. Die Reihenfolge zaehlt.
/// Veroeffentlicht waren 1 mit 0.3, 2 mit 0.4, 3 mit 0.5, 4 mit 0.6, 6 mit 0.7, 7 mit 0.8,
/// 8 mit 0.10, 9 mit 0.11, 10 mit 0.12 bis 0.14 und 11 seit 0.15. Fassung 5 gab es nur
/// zwischen zwei Versionen. 12 aendert nur den Inhalt der Musikeinstellungen.
const PARTS: [(&str, i64, i64); 16] = [
    ("bots", 1, END),
    ("login", 2, 2),
    ("accounts", 3, END),
    ("second", 5, END),
    ("uptime", 4, END),
    ("auth_6", 6, END),
    ("uptime_6", 6, END),
    ("auth_7", 7, END),
    ("auth_8", 8, END),
    ("auth_9", 9, END),
    ("feeds", 9, END),
    ("journal", 9, END),
    ("extras", 10, END),
    ("queues", 10, END),
    ("metrics", 11, END),
    ("configs", 11, END),
];

/// Der Bot, der lief, und ein Entwurf ohne Token.
pub const NOVA: &str = "6f1c2a52-8d0e-4f5b-9b55-0a1d3c5e7f01";
pub const DRAFT: &str = "6f1c2a52-8d0e-4f5b-9b55-0a1d3c5e7f02";
pub const TOKEN: &str = "TESTTESTTESTTESTTESTALTE.GEHEIM.000000000000000000000000000042";

/// Das Geraet, an dem dieses Konto vor dem Update angemeldet war.
pub fn cookie(name: &str) -> String {
    format!("bmi_session={}", session(name))
}

fn session(name: &str) -> String {
    format!("alte-sitzung-von-{name}")
}

fn sum(text: &str) -> String {
    let sum = Sha256::digest(text.as_bytes());
    sum.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Mit den schwaecheren Werten, die bis 0.6 ueblich waren.
fn hash() -> String {
    let hash = argon2::Argon2::default().hash_password(PASSWORD.as_bytes());
    hash.unwrap().to_string()
}

fn piece(name: &str) -> &'static str {
    let all = SCHEMAS.split("-- @").skip(1);
    all.filter_map(|piece| piece.split_once('\n'))
        .find(|(own, _)| own.trim() == name)
        .unwrap_or_else(|| panic!("{name} fehlt in schemas.sql"))
        .1
}

/// Legt eine Datenbank dieser Fassung mit Inhalt an.
pub fn build(file: &Path, version: i64) {
    assert!((1..=LATEST).contains(&version));
    let mut db = Connection::open(file).unwrap();
    db.execute_batch("PRAGMA foreign_keys = ON").unwrap();
    let tx = db.transaction().unwrap();
    for (name, first, last) in PARTS {
        if (first..=last).contains(&version) {
            tx.execute_batch(piece(name)).unwrap();
        }
    }
    for (first, sql) in contents(version) {
        if version >= first {
            tx.execute_batch(&sql)
                .unwrap_or_else(|e| panic!("Fassung {version}, Inhalt ab {first}: {e}"));
        }
    }
    tx.pragma_update(None, "user_version", version).unwrap();
    tx.commit().unwrap();
}

/// Ab welcher Fassung es den Inhalt gibt.
fn contents(version: i64) -> Vec<(i64, String)> {
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    let now = now.unwrap().as_secs() as i64;
    let (hash, day) = (hash(), now / 86_400);
    let sealed = Secret::parse(TOKEN).unwrap().seal().unwrap();
    let presence = r#"{"status":"online","lines":[{"kind":"listening","text":"/help"}],"every":60,"song":false}"#;

    let mut all = vec![(
        1,
        format!(
            r#"INSERT INTO bots VALUES
                 ('{NOVA}', 0, 'Nova', '["ping","levels"]', 'Nett sein', '{sealed}', NULL,
                  '{presence}', 1200000000000000002, 1),
                 ('{DRAFT}', 1, 'Entwurf', '["ping"]', '', NULL, NULL, '{presence}', NULL, 0);
               INSERT INTO data VALUES
                 ('{NOVA}', 'levels', 5, '', '', '{{"rewards":{{"10":"8"}},"text":"Glückwunsch"}}'),
                 ('{NOVA}', 'levels', 5, 'users', '7', '{{"xp":10,"messages":3,"voice":0}}'),
                 ('{NOVA}', 'levels', 5, 'users', '8', '{{"xp":20,"messages":4,"voice":1}}'),
                 ('{NOVA}', 'levels', 1200000000000000001, 'users', '7', '{{"xp":1}}'),
                 ('{NOVA}', 'economy', 5, '', '', '{{"unit":"Taler"}}'),
                 ('{NOVA}', 'economy', 5, 'users', '7', '{{"coins":50,"items":{{"Hut":1}}}}'),
                 ('{NOVA}', 'welcome', 5, '', '', '{{"channel":"6","text":"Hallo \"{{user}}\""}}');"#
        ),
    )];
    // Fassung 2 kannte nur ein Passwort fuer alle.
    if version == 2 {
        let id = sum(&session("admin"));
        all.push((
            2,
            format!(
                "INSERT INTO login VALUES (1, '{hash}');
                 INSERT INTO sessions VALUES ('{id}', {now});"
            ),
        ));
    }
    let sessions: String = ["Chef", "Anna", "Bert"]
        .map(|name| {
            let id = sum(&session(name));
            let account = name.to_lowercase();
            format!(
                "INSERT INTO sessions (id, account, created) VALUES ('{id}', '{account}', {now});"
            )
        })
        .concat();
    all.push((
        3,
        format!(
            "INSERT INTO accounts (id, name, key, hash, admin, bots, created) VALUES
               ('chef', 'Chef', 'chef', '{hash}', 1, 0, 100),
               ('anna', 'Anna', 'anna', '{hash}', 0, 1, 200),
               ('bert', 'Bert', 'bert', '{hash}', 0, 0, 300),
               ('ohne', 'Ohne Passwort', 'ohne passwort', NULL, 0, 0, 400);
             {sessions}
             INSERT INTO invites (id, account, admin, bots, expires) VALUES
               ('offen', NULL, 0, 2, {later}), ('neu', 'ohne', 0, 0, {later});
             INSERT INTO rights VALUES ('anna', '{NOVA}', 1), ('bert', '{NOVA}', 2);
             INSERT INTO history (at, who, bot, what) VALUES
               (100, 'Chef', 'Nova', 'Bot erstellt'), (200, 'Chef', '', 'Anna eingeladen');",
            later = now + 86_400
        ),
    ));
    all.push((
        4,
        format!(
            "INSERT INTO status (bot, shown, hook, seen) VALUES ('{NOVA}', 1, NULL, {now});
             INSERT INTO uptime VALUES ('{NOVA}', {day}, 5000, 60), ('{NOVA}', {day} - 1, 86000, 400);
             INSERT INTO outages (bot, started, ended, told) VALUES
               ('{NOVA}', {now} - 90000, {now} - 89600, 2);
             INSERT INTO incidents (bot, kind, title, text, started, ended) VALUES
               ('{NOVA}', 'maintenance', 'Umzug', 'Neuer Server', 100, 200);"
        ),
    ));
    all.push((
        5,
        "INSERT INTO second VALUES ('ohne', 'unfertig', 0, 0);
         INSERT INTO spares VALUES ('ohne', 'a'), ('ohne', 'b');"
            .into(),
    ));
    all.push((
        6,
        format!(
            "UPDATE accounts SET seen = {now};
             UPDATE sessions SET seen = {now}, proven = {now}, device = 'Firefox auf Linux',
               source = 'hier';
             INSERT INTO groups VALUES ('g', 'Helfer', 'helfer', 'Für alle', 1, 0, 1);
             INSERT INTO members VALUES ('bert', 'g');
             INSERT INTO group_rights VALUES ('g', '{NOVA}', 2);
             INSERT INTO invite_groups VALUES ('offen', 'g');
             INSERT INTO devices VALUES ('chef', 'geraet', 'hier', {now});
             INSERT INTO passkeys VALUES ('p', 'ohne', 'Telefon', 'localhost', -7, x'00ff', 3, 100, NULL);
             INSERT INTO watchers VALUES ('w', 'Grafana', 100, NULL);"
        ),
    ));
    all.push((
        7,
        format!(
            "INSERT INTO open_bots VALUES ('{NOVA}');
             INSERT INTO guests VALUES ('gast', '7', 'Gast', '[\"5\"]', {now});"
        ),
    ));
    all.push((
        8,
        format!(
            r#"INSERT INTO settings VALUES ('legal', '{{"imprint":"Muster","privacy":"Beispiel"}}');
               INSERT INTO former VALUES ('Früher', {now});"#
        ),
    ));
    all.push((
        9,
        format!(
            r#"INSERT INTO tastes VALUES ('anna', 'look', '{{"strength":50,"length":4,"start":"home"}}');
               INSERT INTO feeds VALUES ('f', 'neues', 'Neues', '', '', 1, 1, 100);
               INSERT INTO posts VALUES ('p', 'f', 'Erster Eintrag', 'Text', '', 200);
               INSERT INTO journal VALUES
                 ('{NOVA}', 1, {now} * 1000, 1, '', 'Mit Discord verbunden', NULL, 1, NULL),
                 ('{NOVA}', 2, {now} * 1000, 1, 'ping', '/ping', '5', 4, 12);"#
        ),
    ));
    all.push((
        10,
        format!(
            "UPDATE status SET about = 'Unser Bot';
             INSERT INTO queues VALUES ('q', '{NOVA}', '5', 'Feier', 'view', 1, {now}, {now} + 86400);"
        ),
    ));
    all.push((
        11,
        format!(
            r#"INSERT INTO metric_load VALUES (0, 60, {now} / 60 * 60, 6, 100, 200, 300, 400);
               INSERT INTO metric_pings VALUES ('{NOVA}', 60, {now} / 60 * 60, 6, 240, 60);
               INSERT INTO metric_commands VALUES ('{NOVA}', 60, {now} / 60 * 60, '/ping', 4, 0, 50);
               INSERT INTO configs VALUES
                 ('{NOVA}', 1, 100, 'new', 'Nova', '["ping"]', ''),
                 ('{NOVA}', 2, 200, 'edit', 'Nova', '["ping","levels"]', 'Nett sein'),
                 ('{DRAFT}', 1, 300, 'new', 'Entwurf', '["ping"]', '');"#
        ),
    ));
    let music = if version < 12 {
        r#"{"settings":{"dj":"8"}}"#
    } else {
        r#"{"settings":{"djs":["8","9"],"rights":{"stop":"team"}}}"#
    };
    all.push((
        11,
        format!("INSERT INTO data VALUES ('{NOVA}', 'music', 5, '', '', '{music}');"),
    ));
    all
}
