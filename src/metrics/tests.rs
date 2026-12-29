use super::*;
use crate::{
    manager::Status,
    system::{Own, Space},
};

/// Montag, 28.12.2026, 11:00 Uhr in Deutschland.
const NOW: u64 = 1_798_452_000;

fn db() -> Connection {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch("PRAGMA foreign_keys = ON; CREATE TABLE bots (id TEXT PRIMARY KEY) STRICT;")
        .unwrap();
    db.execute_batch(SCHEMA).unwrap();
    db
}

fn bot(db: &Connection) -> Arc<Bot> {
    let bot = Arc::new(Bot::for_test(&[]));
    db.execute("INSERT INTO bots VALUES (?1)", [&bot.id])
        .unwrap();
    bot
}

fn asked(bot: &Bot, named: bool) -> Asked {
    Asked {
        id: bot.id.clone(),
        name: "Nova".into(),
        named,
    }
}

fn number(db: &Connection, query: &str) -> i64 {
    db.query_row(query, [], |r| r.get(0)).unwrap()
}

const MILLI: Duration = Duration::from_millis(1);

fn reading(cpu: f32, used: u64, own: f32, memory: u64) -> Reading {
    Reading {
        cpu: Some(cpu),
        memory: Some(Space { used, total: 1000 }),
        program: Own {
            cpu: Some(own),
            memory: Some(memory),
        },
    }
}

#[test]
fn every_value_lands_in_all_steps_and_adds_up() {
    let mut db = db();
    let bot = bot(&db);
    let none = Mutex::default();
    bot.usage.command_at(NOW, Some("/ping"), 10 * MILLI, false);
    bot.usage
        .command_at(NOW + 59, Some("/ping"), 30 * MILLI, true);
    bot.usage.ping_at(NOW, 40);
    save(&mut db, std::slice::from_ref(&bot), &none).unwrap();
    // Eine Minute, die schon in der Datenbank steht, wird ergänzt und nicht ersetzt.
    bot.usage.command_at(NOW + 5, Some("/ping"), MILLI, false);
    bot.usage.command_at(NOW + 5, None, MILLI, false);
    bot.usage.ping_at(NOW + 70, 80);
    save(&mut db, std::slice::from_ref(&bot), &none).unwrap();
    assert!(bot.usage.take().is_empty());
    for (step, _) in STEPS {
        let query = format!(
            "SELECT group_concat(name || uses || '-' || failed || '-' || took, ' ')
             FROM (SELECT * FROM metric_commands WHERE step = {step} ORDER BY name)"
        );
        let found: String = db.query_row(&query, [], |r| r.get(0)).unwrap();
        assert_eq!(found, "/ping3-1-41 own1-0-1", "{step}");
        let query =
            format!("SELECT sum(sum) * 100 + max(peak) FROM metric_pings WHERE step = {step}");
        assert_eq!(number(&db, &query), 12_080, "{step}");
    }

    // Nimmt die Datenbank nichts an, geht nichts verloren und nichts zählt doppelt.
    let loads = Mutex::default();
    note_load(&mut lock(&loads), NOW, MAIN, &reading(10.0, 500, 1.0, 20));
    bot.usage.command_at(NOW, Some("/ping"), MILLI, false);
    db.pragma_update(None, "query_only", true).unwrap();
    assert!(save(&mut db, std::slice::from_ref(&bot), &loads).is_err());
    bot.usage.command_at(NOW, Some("/ping"), MILLI, false);
    db.pragma_update(None, "query_only", false).unwrap();
    save(&mut db, &[bot], &loads).unwrap();
    let query = "SELECT uses FROM metric_commands WHERE step = 60 AND name = '/ping'";
    assert_eq!(number(&db, query), 5);
    let query = "SELECT count(*) FROM metric_load WHERE samples = 1";
    assert_eq!(number(&db, query), 6, "Gerät und Programm in drei Stufen");
}

#[test]
fn a_deleted_bot_leaves_nothing_behind() {
    let mut db = db();
    let (gone, stays) = (bot(&db), bot(&db));
    let bots = [gone.clone(), stays];
    let use_all = || {
        for bot in &bots {
            bot.usage.command_at(NOW, Some("/ping"), MILLI, false);
            bot.usage.ping_at(NOW, 40);
        }
    };
    let rows =
        "SELECT (SELECT count(*) FROM metric_commands) + (SELECT count(*) FROM metric_pings)";
    use_all();
    save(&mut db, &bots, &Mutex::default()).unwrap();
    assert_eq!(number(&db, rows), 12);
    db.execute("DELETE FROM bots WHERE id = ?1", [&gone.id])
        .unwrap();
    assert_eq!(number(&db, rows), 6);
    // Was ein Arbeiter danach noch schreiben will, kommt nicht wieder.
    use_all();
    save(&mut db, &bots, &Mutex::default()).unwrap();
    assert_eq!(number(&db, rows), 6);
}

#[test]
fn storage_stays_bounded() {
    let mut db = db();
    let bot = bot(&db);
    let loads = Mutex::default();
    // Vierzig Tage lang ein Befehl und eine Messung je zehn Minuten, zuletzt jede Minute.
    let start = NOW - 40 * DAY;
    let mut at = start;
    while at < NOW {
        bot.usage.command_at(at, Some("/ping"), MILLI, false);
        bot.usage.ping_at(at, 40);
        note_load(&mut lock(&loads), at, MAIN, &reading(1.0, 1, 1.0, 1));
        save(&mut db, std::slice::from_ref(&bot), &loads).unwrap();
        at += if NOW - at > 2 * DAY { 6 * HOUR } else { MINUTE };
    }
    bot.usage
        .command_at(NOW + 9 * DAY, Some("/ping"), MILLI, false);
    save(&mut db, std::slice::from_ref(&bot), &loads).unwrap();
    tidy(&mut db, NOW).unwrap();
    for table in ["metric_commands", "metric_pings", "metric_load"] {
        for (step, keep) in STEPS {
            let query = format!("SELECT min(at) FROM {table} WHERE step = {step}");
            assert!(number(&db, &query) as u64 >= NOW - keep, "{table} {step}");
            let query = format!("SELECT count(*) FROM {table} WHERE step = {step}");
            let most = keep / step * if table == "metric_load" { 2 } else { 1 };
            let rows = number(&db, &query) as u64;
            assert!(rows > 0 && rows <= most, "{table} {step}: {rows}");
        }
        let query = format!("SELECT max(at) FROM {table}");
        assert!(number(&db, &query) as u64 <= NOW, "{table}");
    }
    let query = "SELECT min(at) FROM metric_commands WHERE step = 3600";
    assert!((number(&db, query) as u64) < NOW - 30 * DAY);

    // Auch die Zahl der Namen ist begrenzt, die Summe stimmt trotzdem.
    let at = NOW - DAY / 2;
    let clear = "DELETE FROM metric_commands";
    db.execute(clear, []).unwrap();
    for n in 0..100 {
        bot.usage
            .command_at(at, Some(&format!("/b{n}")), MILLI, false);
        save(&mut db, std::slice::from_ref(&bot), &loads).unwrap();
    }
    let query = "SELECT count(*) * 1000 + sum(uses) FROM metric_commands WHERE step = 60";
    assert_eq!(number(&db, query), (MAX_NAMES + 1) * 1000 + 100);
    let query = "SELECT uses FROM metric_commands WHERE step = 60 AND name = ''";
    assert_eq!(number(&db, query), 100 - MAX_NAMES);

    // Und was im Arbeitsspeicher wartet.
    for n in 0..2 * MAX_WAITING as u64 {
        bot.usage.command_at(n * MINUTE, None, MILLI, false);
        bot.usage.ping_at(n * MINUTE, 1);
    }
    let waiting = bot.usage.take();
    assert_eq!(waiting.commands.len(), MAX_WAITING);
    assert_eq!(waiting.pings.len(), MAX_WAITING);
}

#[test]
fn a_report_covers_the_whole_span() {
    let mut db = db();
    let (one, two) = (bot(&db), bot(&db));
    let loads = Mutex::default();
    let measured = NOW - 2 * HOUR;
    for (process, cpu) in [(MAIN, 2.0), (2, 3.0)] {
        let mut loads = lock(&loads);
        note_load(&mut loads, measured, process, &reading(20.0, 400, cpu, 50));
        note_load(
            &mut loads,
            measured + 15,
            process,
            &reading(40.0, 600, cpu, 70),
        );
    }
    one.usage
        .command_at(measured, Some("/ping"), 10 * MILLI, false);
    one.usage
        .command_at(measured, Some("/play"), 30 * MILLI, true);
    one.usage
        .command_at(measured, Some("/play"), 50 * MILLI, false);
    two.usage
        .command_at(measured, Some("/geheim"), MILLI, false);
    one.usage.ping_at(measured, 40);
    one.usage.ping_at(measured, 60);
    two.usage.ping_at(measured, 200);
    save(&mut db, &[one.clone(), two.clone()], &loads).unwrap();
    let now = NOW + 30;
    for (text, count, step) in [
        ("1h", 60, 60),
        ("6h", 72, 300),
        ("24h", 144, 600),
        ("7d", 168, 3600),
        ("30d", 180, 14_400),
    ] {
        let span = Span::parse(text).unwrap();
        let all = vec![asked(&one, true), asked(&two, false)];
        let found = read(&db, span, all, true, now).unwrap();
        let server = found.server.unwrap();
        for length in [
            found.commands.len(),
            found.latency.len(),
            server.cpu.len(),
            server.program_memory.len(),
        ] {
            assert_eq!(length, count, "{text}");
        }
        assert_eq!(found.step, step, "{text}");
        assert!(found.from + step * count as u64 > now && found.from <= now);
        assert!(found.hidden);
        assert_eq!(found.since, Some(NOW - 2 * HOUR));
        // Montag, 9 Uhr in Deutschland.
        assert_eq!(found.activity.hours[0][9], 4, "{text}");
        assert_eq!(found.activity.hours.iter().flatten().sum::<u64>(), 4);
        assert_eq!(found.activity.days, if text == "30d" { 28 } else { 7 });
        if text == "1h" {
            assert_eq!(found.totals, Totals::default());
            assert!(found.top.is_empty() && server.cpu.iter().all(Option::is_none));
            // Es lief, nur benutzt hat ihn niemand.
            assert!(found.commands.iter().all(|n| *n == Some(0)));
            continue;
        }
        let n = ((measured - found.from) / step) as usize;
        assert_eq!(found.commands[n], Some(4), "{text}");
        assert_eq!(found.commands[0], None, "vor der ersten Messung: {text}");
        assert_eq!(found.latency[n], Some(100));
        assert_eq!((found.totals.commands, found.totals.failed), (4, 1));
        assert_eq!(found.bots[0].totals.took, Some(30));
        assert_eq!(found.bots[0].totals.latency, Some(50));
        assert_eq!(found.bots[1].totals.latency_peak, Some(200));
        let top: Vec<_> = found.top.iter().map(|t| (&*t.name, t.uses)).collect();
        assert_eq!(top, [("/play", 2), ("/ping", 1)], "{text}");
        assert_eq!((server.cpu[n], server.cpu_peak), (Some(30.0), Some(40.0)));
        assert_eq!((server.memory[n], server.total), (Some(500), 1000));
        assert_eq!(server.program_cpu[n], Some(5.0), "beide Prozesse");
        assert_eq!(server.program_memory[n], Some(120));
    }
    assert_eq!(Span::parse("1y"), None);
    let span = Span::Day;
    let found = read(&db, span, vec![asked(&two, false)], false, now).unwrap();
    assert!(found.server.is_none() && found.top.is_empty());
    assert_eq!(found.totals.commands, 1);
}

#[test]
fn hours_follow_the_german_clock() {
    assert_eq!(local(NOW), (0, 11));
    // Sonntag, 27.12.2026, 23:00 UTC ist in Deutschland schon Montag.
    assert_eq!(local(NOW - 11 * HOUR), (0, 0));
    assert_eq!(local(NOW - 12 * HOUR), (6, 23));
    // Mittwoch, 1.7.2026, 10:00 UTC, Sommerzeit.
    assert_eq!(local(1_782_900_000), (2, 12));
}

#[tokio::test]
async fn measuring_reaches_the_database_and_the_reader() {
    let name = format!("discord-bmi-messwerte-{}", uuid::Uuid::new_v4());
    let folder = std::env::temp_dir().join(name);
    std::fs::create_dir(&folder).unwrap();
    let file = folder.join("discord-bmi.db");
    let bot = Arc::new(Bot::for_test(&[]));
    let (mut db, _) = Db::open(&file).unwrap();
    db.metrics(|db| {
        let query = "INSERT INTO bots (id, position, name, modules, rules, presence, running)
                     VALUES (?1, 0, 'Nova', '[]', '', '{}', 1)";
        db.execute(query, [&bot.id])
    })
    .unwrap();
    bot.live_for_test(|live| {
        live.status = Status::Online;
        live.latency = Some(42);
    });
    bot.usage.command(Some("/ping"), MILLI, false);
    let db = Arc::new(Mutex::new(db));
    let own = bot.clone();
    let pending = Pending::default();
    let task = run(
        db.clone(),
        move || vec![own.clone()],
        MAIN,
        10 * MILLI,
        pending.clone(),
    );
    let task = tokio::spawn(task);
    let metrics = Metrics::open(&file).unwrap();
    let mut found = None;
    for _ in 0..500 {
        tokio::time::sleep(10 * MILLI).await;
        let report = metrics.report(Span::Hour, vec![asked(&bot, true)], true);
        let report = report.await.unwrap();
        let cpu = report.server.as_ref().unwrap().cpu.iter().flatten().count();
        if report.totals.latency.is_some() && cpu > 0 {
            found = Some(report);
            break;
        }
    }
    task.abort();
    let _ = task.await;
    let found = found.expect("Messwerte in der Datenbank");
    assert_eq!((found.totals.commands, found.totals.latency), (1, Some(42)));
    assert_eq!(found.top[0].name, "/ping");
    // Beim Beenden kommt auch das Letzte noch an.
    bot.usage.command(None, MILLI, false);
    note_load(
        &mut lock(&pending.0),
        now(),
        MAIN,
        &reading(100.0, 900, 2.0, 20),
    );
    finish(db.clone(), vec![bot.clone()], &pending).await;
    let last = metrics.report(Span::Hour, vec![asked(&bot, true)], true);
    let last = last.await.unwrap();
    assert_eq!(last.server.unwrap().cpu_peak, Some(100.0));
    assert_eq!((last.totals.commands, last.top[1].name.as_str()), (2, OWN));
    drop((db, metrics));
    let _ = std::fs::remove_dir_all(&folder);
}
