//! Messwerte ueber bis zu 30 Tage: Auslastung, Laufzeit zu Discord und Befehle.
//!
//! Jeder Prozess misst selbst und schreibt einmal in der Minute, was zusammenkam. Der
//! Hauptprozess liest alles aus der gemeinsamen Datenbank. So ist es gleich, ob die Bots in
//! einem Prozess laufen oder in mehreren.
//!
//! Jeder Wert landet gleich in drei Stufen, die feinen werden bald wieder geloescht
//! (`STEPS`). Gespeichert sind nur Summen: Wer einen Befehl benutzt hat, auf welchem Server
//! und mit welchen Angaben, kommt hier nie an. Selbst gewaehlte Namen von Befehlen auch
//! nicht, sie zaehlen zusammen als `OWN`.

use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};

use rusqlite::{params, Connection, Transaction, TransactionBehavior};
use serde::Serialize;

use crate::{
    discord::kit::{berlin, now},
    manager::{blocking, lock, Bot},
    state::{self, Db},
    system::{Meter, Reading},
};

/// Neu in Fassung 11. Mit einem Bot verschwinden auch seine Messwerte.
///
/// `metric_load.process`: 0 ist das ganze Geraet, 1 der Hauptprozess, danach die Arbeiter.
/// Prozent stehen als Zehntel in der Datenbank.
pub const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS metric_load (
    process INTEGER NOT NULL,
    step INTEGER NOT NULL,
    at INTEGER NOT NULL,
    samples INTEGER NOT NULL,
    cpu INTEGER NOT NULL,
    cpu_peak INTEGER NOT NULL,
    memory INTEGER NOT NULL,
    total INTEGER NOT NULL,
    PRIMARY KEY (process, step, at)
) STRICT, WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS metric_pings (
    bot TEXT NOT NULL REFERENCES bots (id) ON DELETE CASCADE,
    step INTEGER NOT NULL,
    at INTEGER NOT NULL,
    samples INTEGER NOT NULL,
    sum INTEGER NOT NULL,
    peak INTEGER NOT NULL,
    PRIMARY KEY (bot, step, at)
) STRICT, WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS metric_commands (
    bot TEXT NOT NULL REFERENCES bots (id) ON DELETE CASCADE,
    step INTEGER NOT NULL,
    at INTEGER NOT NULL,
    name TEXT NOT NULL,
    uses INTEGER NOT NULL,
    failed INTEGER NOT NULL,
    took INTEGER NOT NULL,
    PRIMARY KEY (bot, step, at, name)
) STRICT, WITHOUT ROWID;
";

const MINUTE: u64 = 60;
const HOUR: u64 = 3600;
const DAY: u64 = 24 * HOUR;
/// Sekunden je Zeile und wie lange sie bleibt.
const STEPS: [(u64, u64); 3] = [
    (MINUTE, 90 * MINUTE),
    (5 * MINUTE, 26 * HOUR),
    (HOUR, 31 * DAY),
];
/// So oft wird gemessen.
const EVERY: Duration = Duration::from_secs(15);
/// Jedes wievielte Mal kommt alles in die Datenbank.
const SAVE: u64 = 4;
/// Und jedes wievielte Mal faellt Altes weg.
const TIDY: u64 = 40;
/// So viele verschiedene Befehle zaehlen je Bot und Zeile, die uebrigen zusammen als `OTHER`.
const MAX_NAMES: i64 = 40;
/// So viel wartet hoechstens, solange die Datenbank nichts annimmt.
const MAX_WAITING: usize = 5000;
/// So viele Befehle nennt eine Auswertung.
const MAX_TOP: usize = 15;
/// Eigene Befehle und Sounds. Ihre Namen haben sich Leute ausgedacht.
pub const OWN: &str = "own";
const OTHER: &str = "";

/// Nummer des Geraets, siehe `SCHEMA`.
const DEVICE: i64 = 0;
pub const MAIN: i64 = 1;

fn begin(at: u64, step: u64) -> u64 {
    at / step * step
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Used {
    uses: u64,
    failed: u64,
    /// Millisekunden zusammen.
    took: u64,
}

impl Used {
    fn add(&mut self, other: Self) {
        self.uses += other.uses;
        self.failed += other.failed;
        self.took += other.took;
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Pings {
    samples: u64,
    sum: u64,
    peak: u64,
}

impl Pings {
    fn add(&mut self, other: Self) {
        self.samples += other.samples;
        self.sum += other.sum;
        self.peak = self.peak.max(other.peak);
    }

    fn mean(self) -> Option<u64> {
        (self.samples > 0).then(|| self.sum / self.samples)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Load {
    samples: u64,
    cpu: u64,
    cpu_peak: u64,
    memory: u64,
    total: u64,
}

impl Load {
    fn add(&mut self, other: Self) {
        self.samples += other.samples;
        self.cpu += other.cpu;
        self.cpu_peak = self.cpu_peak.max(other.cpu_peak);
        self.memory += other.memory;
        self.total = self.total.max(other.total);
    }
}

/// Nach Prozess und Minute.
type Loads = BTreeMap<(i64, u64), Load>;

/// Auch beim geordneten Beenden sind die noch nicht geschriebenen Messungen erreichbar.
#[derive(Clone, Default)]
pub(crate) struct Pending(Arc<Mutex<Loads>>);

/// Was bei einem Bot seit dem letzten Speichern zusammenkam.
#[derive(Default)]
pub struct Usage(Mutex<Waiting>);

/// Nach Minute, bei den Befehlen auch nach Namen.
#[derive(Default)]
struct Waiting {
    commands: BTreeMap<(u64, String), Used>,
    pings: BTreeMap<u64, Pings>,
}

impl Waiting {
    fn is_empty(&self) -> bool {
        self.commands.is_empty() && self.pings.is_empty()
    }

    fn trim(&mut self) {
        while self.commands.len() > MAX_WAITING {
            self.commands.pop_first();
        }
        while self.pings.len() > MAX_WAITING {
            self.pings.pop_first();
        }
    }
}

impl Usage {
    /// Ein ausgefuehrter Befehl. `None`: Den Namen hat sich jemand ausgedacht.
    pub fn command(&self, name: Option<&str>, took: Duration, failed: bool) {
        self.command_at(now(), name, took, failed);
    }

    fn command_at(&self, at: u64, name: Option<&str>, took: Duration, failed: bool) {
        let used = Used {
            uses: 1,
            failed: failed.into(),
            took: took.as_millis() as u64,
        };
        let key = (begin(at, MINUTE), name.unwrap_or(OWN).to_owned());
        let mut waiting = lock(&self.0);
        waiting.commands.entry(key).or_default().add(used);
        waiting.trim();
    }

    fn ping_at(&self, at: u64, millis: u64) {
        let ping = Pings {
            samples: 1,
            sum: millis,
            peak: millis,
        };
        let mut waiting = lock(&self.0);
        let minute = waiting.pings.entry(begin(at, MINUTE));
        minute.or_default().add(ping);
        waiting.trim();
    }

    fn take(&self) -> Waiting {
        std::mem::take(&mut *lock(&self.0))
    }

    /// Das Speichern ging schief, beim naechsten Mal kommt es mit.
    fn give_back(&self, old: Waiting) {
        let mut waiting = lock(&self.0);
        for (key, used) in old.commands {
            waiting.commands.entry(key).or_default().add(used);
        }
        for (at, pings) in old.pings {
            waiting.pings.entry(at).or_default().add(pings);
        }
        waiting.trim();
    }
}

fn note_load(loads: &mut Loads, at: u64, process: i64, reading: &Reading) {
    let tenths = |percent: f32| (percent * 10.0).round() as u64;
    let device = reading.cpu.zip(reading.memory);
    let device = device.map(|(cpu, memory)| (cpu, memory.used));
    let program = reading.program.cpu.zip(reading.program.memory);
    // Die Arbeiter sehen dasselbe Geraet, das zaehlt nur einmal.
    let device = device.filter(|_| process == MAIN);
    for (process, found) in [(DEVICE, device), (process, program)] {
        let Some((cpu, memory)) = found else { continue };
        let load = Load {
            samples: 1,
            cpu: tenths(cpu),
            cpu_peak: tenths(cpu),
            memory,
            total: reading.memory.map_or(0, |all| all.total),
        };
        let key = (process, begin(at, MINUTE));
        loads.entry(key).or_default().add(load);
    }
    while loads.len() > MAX_WAITING {
        loads.pop_first();
    }
}

/// Misst, bis das Programm endet. `bots` nennt die Bots dieses Prozesses.
pub(crate) async fn measure(
    db: Arc<Mutex<Db>>,
    bots: impl Fn() -> Vec<Arc<Bot>> + Send + 'static,
    process: i64,
    pending: Pending,
) {
    run(db, bots, process, EVERY, pending).await;
}

async fn run(
    db: Arc<Mutex<Db>>,
    bots: impl Fn() -> Vec<Arc<Bot>> + Send + 'static,
    process: i64,
    every: Duration,
    Pending(loads): Pending,
) {
    let mut meter = Meter::new();
    let mut round = 0;
    loop {
        tokio::time::sleep(every).await;
        round = (round + 1) % TIDY;
        let (now, bots) = (now(), bots());
        for bot in &bots {
            if let Some(latency) = bot.latency() {
                bot.usage.ping_at(now, latency);
            }
        }
        note_load(&mut lock(&loads), now, process, &meter.read());
        if round.is_multiple_of(SAVE) {
            write(db.clone(), bots, loads.clone()).await;
        }
        if process == MAIN && round == SAVE {
            let db = db.clone();
            let done = blocking(move || lock(&db).metrics(|db| tidy(db, now))).await;
            if let Err(e) = done.and_then(|done| done) {
                tracing::warn!("Alte Messwerte konnten nicht gelöscht werden: {e}");
            }
        }
    }
}

/// Schreibt beim Beenden, was noch wartet.
pub(crate) async fn finish(db: Arc<Mutex<Db>>, bots: Vec<Arc<Bot>>, pending: &Pending) {
    write(db, bots, pending.0.clone()).await;
}

async fn write(db: Arc<Mutex<Db>>, bots: Vec<Arc<Bot>>, loads: Arc<Mutex<Loads>>) {
    let work = move || lock(&db).metrics(|db| save(db, &bots, &loads));
    if let Err(e) = blocking(work).await.and_then(|done| done) {
        tracing::warn!("Die Messwerte konnten nicht gespeichert werden: {e}");
    }
}

fn save(db: &mut Connection, bots: &[Arc<Bot>], loads: &Mutex<Loads>) -> rusqlite::Result<()> {
    let taken = bots.iter().map(|bot| (bot, bot.usage.take()));
    let taken: Vec<_> = taken.filter(|(_, new)| !new.is_empty()).collect();
    let load = std::mem::take(&mut *lock(loads));
    if taken.is_empty() && load.is_empty() {
        return Ok(());
    }
    let mut store = || {
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        for (step, _) in STEPS {
            for ((process, at), load) in &load {
                save_load(&tx, *process, step, begin(*at, step), load)?;
            }
            for (bot, new) in &taken {
                for (at, pings) in &new.pings {
                    save_pings(&tx, &bot.id, step, begin(*at, step), pings)?;
                }
                for ((at, name), used) in &new.commands {
                    save_command(&tx, &bot.id, step, begin(*at, step), name, used)?;
                }
            }
        }
        tx.commit()
    };
    let done = store();
    if done.is_err() {
        for (bot, new) in taken {
            bot.usage.give_back(new);
        }
        let mut waiting = lock(loads);
        for (key, load) in load {
            waiting.entry(key).or_default().add(load);
        }
    }
    done
}

fn save_load(tx: &Transaction, process: i64, step: u64, at: u64, l: &Load) -> rusqlite::Result<()> {
    tx.prepare_cached(
        "INSERT INTO metric_load VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT DO UPDATE SET samples = samples + ?4, cpu = cpu + ?5,
         cpu_peak = max(cpu_peak, ?6), memory = memory + ?7, total = max(total, ?8)",
    )?
    .execute(params![
        process,
        step as i64,
        at as i64,
        l.samples as i64,
        l.cpu as i64,
        l.cpu_peak as i64,
        l.memory as i64,
        l.total as i64,
    ])?;
    Ok(())
}

/// Wurde der Bot inzwischen geloescht, passiert nichts.
fn save_pings(tx: &Transaction, bot: &str, step: u64, at: u64, p: &Pings) -> rusqlite::Result<()> {
    tx.prepare_cached(
        "INSERT INTO metric_pings SELECT ?1, ?2, ?3, ?4, ?5, ?6
         WHERE EXISTS (SELECT 1 FROM bots WHERE id = ?1)
         ON CONFLICT DO UPDATE SET samples = samples + ?4, sum = sum + ?5, peak = max(peak, ?6)",
    )?
    .execute(params![
        bot,
        step as i64,
        at as i64,
        p.samples as i64,
        p.sum as i64,
        p.peak as i64,
    ])?;
    Ok(())
}

fn save_command(
    tx: &Transaction,
    bot: &str,
    step: u64,
    at: u64,
    name: &str,
    used: &Used,
) -> rusqlite::Result<()> {
    let (step, at) = (step as i64, at as i64);
    let query = "SELECT count(*), coalesce(max(name = ?4), 0) FROM metric_commands
                 WHERE bot = ?1 AND step = ?2 AND at = ?3";
    let (names, known): (i64, bool) = tx
        .prepare_cached(query)?
        .query_row(params![bot, step, at, name], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let name = match known || names < MAX_NAMES {
        true => name,
        false => OTHER,
    };
    tx.prepare_cached(
        "INSERT INTO metric_commands SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7
         WHERE EXISTS (SELECT 1 FROM bots WHERE id = ?1)
         ON CONFLICT DO UPDATE SET uses = uses + ?5, failed = failed + ?6, took = took + ?7",
    )?
    .execute(params![
        bot,
        step,
        at,
        name,
        used.uses as i64,
        used.failed as i64,
        used.took as i64,
    ])?;
    Ok(())
}

/// Loescht, was aelter ist als seine Stufe erlaubt. Zeilen aus der Zukunft stammen von einer
/// falsch gestellten Uhr.
fn tidy(db: &mut Connection, now: u64) -> rusqlite::Result<()> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    for (step, keep) in STEPS {
        let old = now.saturating_sub(keep) as i64;
        let late = (now + 2 * HOUR) as i64;
        // Die Liste davor laesst SQLite den Schluessel der Tabelle benutzen.
        for (table, own) in [
            (
                "metric_load",
                "process IN (SELECT DISTINCT process FROM metric_load)",
            ),
            ("metric_pings", "bot IN (SELECT id FROM bots)"),
            ("metric_commands", "bot IN (SELECT id FROM bots)"),
        ] {
            for (limit, at) in [("at < ?2", old), ("at > ?2", late)] {
                let query = format!("DELETE FROM {table} WHERE {own} AND step = ?1 AND {limit}");
                tx.execute(&query, params![step as i64, at])?;
            }
        }
    }
    tx.commit()
}

/// Ein Zeitraum zum Ansehen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Span {
    Hour,
    Quarter,
    Day,
    Week,
    Month,
}

impl Span {
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "1h" => Self::Hour,
            "6h" => Self::Quarter,
            "24h" => Self::Day,
            "7d" => Self::Week,
            "30d" => Self::Month,
            _ => return None,
        })
    }

    /// Welche Stufe, wie viele Sekunden je Punkt und wie viele Punkte.
    fn shape(self) -> (u64, u64, usize) {
        match self {
            Self::Hour => (MINUTE, MINUTE, 60),
            Self::Quarter => (5 * MINUTE, 5 * MINUTE, 72),
            Self::Day => (5 * MINUTE, 10 * MINUTE, 144),
            Self::Week => (HOUR, HOUR, 168),
            Self::Month => (HOUR, 4 * HOUR, 180),
        }
    }

    /// Ganze Wochen, damit jeder Wochentag gleich oft vorkommt.
    fn weeks(self) -> u64 {
        match self {
            Self::Month => 4,
            _ => 1,
        }
    }
}

/// Ein Bot, dessen Messwerte gefragt sind.
pub struct Asked {
    pub id: String,
    pub name: String,
    /// Ob auch die Namen seiner Befehle zu sehen sind.
    pub named: bool,
}

/// Zusammengefasst ueber den ganzen Zeitraum.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Totals {
    pub commands: u64,
    /// Discord hat die Antwort darauf abgelehnt.
    pub failed: u64,
    /// Durchschnittliche Dauer in Millisekunden.
    pub took: Option<u64>,
    /// Durchschnittliche Laufzeit zu Discord in Millisekunden.
    pub latency: Option<u64>,
    pub latency_peak: Option<u64>,
}

impl Totals {
    fn of(used: Used, pings: Pings) -> Self {
        Self {
            commands: used.uses,
            failed: used.failed,
            took: (used.uses > 0).then(|| used.took / used.uses),
            latency: pings.mean(),
            latency_peak: (pings.samples > 0).then_some(pings.peak),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Row {
    pub id: String,
    pub name: String,
    #[serde(flatten)]
    pub totals: Totals,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Top {
    /// `own`: eigene Befehle und Sounds, leer: alle uebrigen.
    pub name: String,
    pub uses: u64,
    pub failed: u64,
    pub took: u64,
}

/// Je Punkt ein Wert, `null` ohne Messung.
#[derive(Debug, Default, Serialize)]
pub struct Server {
    /// Prozent ueber alle Kerne.
    pub cpu: Vec<Option<f64>>,
    pub cpu_peak: Option<f64>,
    /// Belegter Arbeitsspeicher in Byte.
    pub memory: Vec<Option<u64>>,
    /// Dieses Programm mit allen Arbeitern.
    pub program_cpu: Vec<Option<f64>>,
    pub program_memory: Vec<Option<u64>>,
    /// Vorhandener Arbeitsspeicher in Byte.
    pub total: u64,
}

#[derive(Debug, Serialize)]
pub struct Activity {
    pub days: u64,
    /// Befehle je Wochentag ab Montag und Stunde, in deutscher Zeit.
    pub hours: [[u64; 24]; 7],
}

#[derive(Debug, Serialize)]
pub struct Report {
    /// Sekunden je Punkt.
    pub step: u64,
    /// Beginn des ersten Punkts, in Sekunden seit 1970.
    pub from: u64,
    pub until: u64,
    /// Seit wann ueberhaupt gemessen wird, auf die Stunde genau.
    pub since: Option<u64>,
    /// `null` vor der ersten Messung.
    pub commands: Vec<Option<u64>>,
    pub latency: Vec<Option<u64>>,
    pub totals: Totals,
    pub bots: Vec<Row>,
    pub top: Vec<Top>,
    /// Bei manchen Bots fehlt das Recht, die Namen der Befehle zu sehen.
    pub hidden: bool,
    pub activity: Activity,
    /// `null`: Das geht dieses Konto nichts an.
    pub server: Option<Server>,
}

/// Liest die Messwerte aller Prozesse.
pub struct Metrics(Arc<tokio::sync::Mutex<Connection>>);

impl Metrics {
    pub fn open(file: &Path) -> Result<Arc<Self>, state::Error> {
        let db = state::connect(file)?;
        db.pragma_update(None, "query_only", true)?;
        Ok(Arc::new(Self(Arc::new(tokio::sync::Mutex::new(db)))))
    }

    /// Nur ueber diese Bots. Immer eine Auswertung nach der anderen, damit viele auf einmal
    /// nicht die Faeden belegen, die auch das Speichern braucht.
    pub async fn report(
        &self,
        span: Span,
        bots: Vec<Asked>,
        server: bool,
    ) -> Result<Report, state::Error> {
        let mut db = self.0.clone().lock_owned().await;
        let work = move || {
            // Alle Abfragen sehen denselben Stand.
            let tx = db.transaction()?;
            read(&tx, span, bots, server, now())
        };
        Ok(blocking(work).await??)
    }
}

fn read(
    db: &Connection,
    span: Span,
    bots: Vec<Asked>,
    server: bool,
    now: u64,
) -> rusqlite::Result<Report> {
    let (tier, step, count) = span.shape();
    let from = begin(now, step) + step - step * count as u64;
    let place = |at: i64| Some((at as u64).checked_sub(from)? / step).map(|n| n as usize);
    let place = |at: i64| place(at).filter(|n| *n < count);
    let days = 7 * span.weeks();
    let week = begin(now, HOUR) + HOUR - days * DAY;

    let query = "SELECT min(at) FROM metric_load WHERE process = ?1 AND step = ?2";
    let since: Option<i64> = db.query_row(query, params![MAIN, HOUR as i64], |r| r.get(0))?;
    let since = since.map(|at| at as u64);

    let mut commands = vec![Used::default(); count];
    let mut pings = vec![Pings::default(); count];
    let mut hours = [[0; 24]; 7];
    let mut names: HashMap<String, Used> = HashMap::new();
    let (mut rows, mut hidden) = (vec![], false);
    for bot in bots {
        let (mut used, mut reached) = (Used::default(), Pings::default());
        hidden |= !bot.named;
        let mut query = db.prepare_cached(
            "SELECT at, name, uses, failed, took FROM metric_commands
             WHERE bot = ?1 AND step = ?2 AND at >= ?3",
        )?;
        let mut found = query.query(params![bot.id, tier as i64, from as i64])?;
        while let Some(row) = found.next()? {
            let Some(n) = place(row.get(0)?) else {
                continue;
            };
            let new = Used {
                uses: row.get::<_, i64>(2)? as u64,
                failed: row.get::<_, i64>(3)? as u64,
                took: row.get::<_, i64>(4)? as u64,
            };
            commands[n].add(new);
            used.add(new);
            if bot.named {
                let name = row.get_ref(1)?.as_str()?;
                match names.get_mut(name) {
                    Some(known) => known.add(new),
                    None => {
                        names.insert(name.to_owned(), new);
                    }
                }
            }
        }
        let mut query = db.prepare_cached(
            "SELECT at, samples, sum, peak FROM metric_pings
             WHERE bot = ?1 AND step = ?2 AND at >= ?3",
        )?;
        let mut found = query.query(params![bot.id, tier as i64, from as i64])?;
        while let Some(row) = found.next()? {
            let Some(n) = place(row.get(0)?) else {
                continue;
            };
            let new = Pings {
                samples: row.get::<_, i64>(1)? as u64,
                sum: row.get::<_, i64>(2)? as u64,
                peak: row.get::<_, i64>(3)? as u64,
            };
            pings[n].add(new);
            reached.add(new);
        }
        let mut query = db.prepare_cached(
            "SELECT at, sum(uses) FROM metric_commands
             WHERE bot = ?1 AND step = ?2 AND at BETWEEN ?3 AND ?4 GROUP BY at",
        )?;
        let mut found = query.query(params![bot.id, HOUR as i64, week as i64, now as i64])?;
        while let Some(row) = found.next()? {
            let (day, hour) = local(row.get::<_, i64>(0)? as u64);
            hours[day][hour] += row.get::<_, i64>(1)? as u64;
        }
        rows.push(Row {
            id: bot.id,
            name: bot.name,
            totals: Totals::of(used, reached),
        });
    }
    let sum = |mut all: Used, one: &Used| {
        all.add(*one);
        all
    };
    let all = commands.iter().fold(Used::default(), sum);
    let mut reached = Pings::default();
    pings.iter().for_each(|one| reached.add(*one));
    let mut top: Vec<_> = names
        .into_iter()
        .map(|(name, used)| Top {
            took: used.took / used.uses.max(1),
            name,
            uses: used.uses,
            failed: used.failed,
        })
        .collect();
    top.sort_by(|a, b| b.uses.cmp(&a.uses).then_with(|| a.name.cmp(&b.name)));
    top.truncate(MAX_TOP);
    let began = |n: usize| {
        let end = from + step * (n as u64 + 1);
        since.is_some_and(|since| end > since)
    };
    Ok(Report {
        step,
        from,
        until: now,
        since,
        commands: commands
            .iter()
            .enumerate()
            .map(|(n, used)| (used.uses > 0 || began(n)).then_some(used.uses))
            .collect(),
        latency: pings.iter().map(|one| one.mean()).collect(),
        totals: Totals::of(all, reached),
        bots: rows,
        top,
        hidden,
        activity: Activity { days, hours },
        server: match server {
            true => Some(read_server(db, tier, from, count, place)?),
            false => None,
        },
    })
}

fn read_server(
    db: &Connection,
    tier: u64,
    from: u64,
    count: usize,
    place: impl Fn(i64) -> Option<usize>,
) -> rusqlite::Result<Server> {
    let mut all: BTreeMap<i64, Vec<Load>> = BTreeMap::new();
    let mut query = db.prepare_cached(
        "SELECT process, at, samples, cpu, cpu_peak, memory, total FROM metric_load
         WHERE process IN (SELECT DISTINCT process FROM metric_load) AND step = ?1 AND at >= ?2",
    )?;
    let mut found = query.query(params![tier as i64, from as i64])?;
    while let Some(row) = found.next()? {
        let Some(n) = place(row.get(1)?) else {
            continue;
        };
        let number = |at: usize| row.get::<_, i64>(at).map(|value| value as u64);
        let load = Load {
            samples: number(2)?,
            cpu: number(3)?,
            cpu_peak: number(4)?,
            memory: number(5)?,
            total: number(6)?,
        };
        let points = all.entry(row.get(0)?);
        points.or_insert_with(|| vec![Load::default(); count])[n].add(load);
    }
    let device = all.remove(&DEVICE).unwrap_or_default();
    let measured = |load: &Load| load.samples > 0;
    let cpu = |load: &Load| load.cpu as f64 / load.samples as f64 / 10.0;
    let short = |percent: f64| (percent * 10.0).round() / 10.0;
    let mut server = Server {
        total: device.iter().map(|load| load.total).max().unwrap_or(0),
        cpu_peak: device
            .iter()
            .filter(|load| measured(load))
            .map(|load| load.cpu_peak as f64 / 10.0)
            .reduce(f64::max),
        ..Server::default()
    };
    for n in 0..count {
        let own = device.get(n).filter(|load| measured(load));
        server.cpu.push(own.map(|load| short(cpu(load))));
        server.memory.push(own.map(|l| l.memory / l.samples));
        // Alle Prozesse zusammen sind das Programm.
        let parts = || all.values().map(|p| p[n]).filter(measured);
        let any = parts().next().is_some();
        let sum: f64 = parts().map(|load| cpu(&load)).sum();
        server.program_cpu.push(any.then(|| short(sum.min(100.0))));
        let sum: u64 = parts().map(|load| load.memory / load.samples).sum();
        server.program_memory.push(any.then_some(sum));
    }
    Ok(server)
}

/// Wochentag ab Montag und Stunde in deutscher Zeit.
fn local(at: u64) -> (usize, usize) {
    let local = at as i64 + berlin(at);
    // Der 1.1.1970 war ein Donnerstag.
    let day = (local.div_euclid(DAY as i64) + 3).rem_euclid(7);
    let hour = local.rem_euclid(DAY as i64) / HOUR as i64;
    (day as usize, hour as usize)
}

#[cfg(test)]
mod tests;
