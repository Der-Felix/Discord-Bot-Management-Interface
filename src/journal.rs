//! Protokoll je Bot fuer das Dashboard, dazu eines fuer das Programm selbst.
//!
//! Es ist begrenzt und nennt weder Mitglieder noch die Inhalte von Nachrichten. Hierher
//! kommt, was die Module selbst melden (`note`, `refused`), und jede Zeile, die mit
//! `bot = …` in der Konsole landet (`Collector`). Alle paar Sekunden landet der Stand in
//! der Datenbank, damit nach einem Neustart noch zu sehen ist, was davor war.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    fmt::Debug,
    future::Future,
    sync::{Arc, LazyLock, Mutex, Weak},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use rusqlite::{params, Connection, Transaction};
use serde::Serialize;
use serenity::all::{GuildId, HttpError};
use tracing::field::{Field, Visit};

use crate::{
    discord::describe_german,
    manager::{lock, MODULES},
};

/// Neu in Fassung 9. `bot` ist leer bei Meldungen des Programms selbst.
pub const SCHEMA: &str = "
CREATE TABLE journal (
    bot TEXT NOT NULL,
    id INTEGER NOT NULL,
    at INTEGER NOT NULL,
    level INTEGER NOT NULL,
    area TEXT NOT NULL,
    text TEXT NOT NULL,
    server TEXT,
    times INTEGER NOT NULL,
    took INTEGER,
    PRIMARY KEY (bot, id)
) STRICT, WITHOUT ROWID;
";

/// Warnungen und Fehler zaehlen getrennt, sonst verdraengt sie der Alltag.
const MAX_CALM: usize = 300;
const MAX_LOUD: usize = 200;
/// So lange bleibt ein Eintrag hoechstens stehen.
const KEEP: u64 = 7 * 86_400;
const MAX_TEXT: usize = 500;
/// Laenger laeuft die ausfuehrliche Aufzeichnung nicht am Stueck.
pub const MAX_MINUTES: u64 = 60;
/// Zeilen von hier stehen schon im Protokoll, der `Collector` laesst sie aus.
pub const OWN: &str = "bot_manager::journal";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Debug,
    Info,
    Warn,
    Error,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Entry {
    pub id: u64,
    /// Millisekunden seit 1970, bei Wiederholungen die letzte.
    pub at: u64,
    pub level: Level,
    /// Name des Moduls oder leer.
    pub area: &'static str,
    pub text: String,
    /// Als Text: Discord-IDs sind fuer JavaScript-Zahlen zu gross.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
    pub times: u32,
    /// Dauer in Millisekunden.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub took: Option<u64>,
}

/// Was seit dem Programmstart zusammenkam.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, serde::Deserialize)]
pub struct Tally {
    pub commands: u64,
    /// Warnungen und Fehler.
    pub trouble: u64,
}

#[derive(Default)]
struct Pages {
    calm: VecDeque<Entry>,
    loud: VecDeque<Entry>,
    next: u64,
    /// Bis dahin zeichnet das Protokoll auch Kleinigkeiten auf, in Sekunden seit 1970.
    detailed: u64,
    tally: Tally,
    changes: Changes,
}

/// Was seit dem letzten Speichern dazukam und was wegfiel, nach Nummern. Kleinigkeiten
/// gehoeren nicht dazu, sie bleiben im Arbeitsspeicher.
#[derive(Default)]
struct Changes {
    new: HashSet<u64>,
    gone: HashSet<u64>,
}

impl Changes {
    fn add(&mut self, entry: &Entry) {
        if entry.level > Level::Debug {
            self.new.insert(entry.id);
        }
    }

    fn remove(&mut self, entry: &Entry) {
        // Was noch nie gespeichert war, muss auch nicht wieder weg.
        if entry.level > Level::Debug && !self.new.remove(&entry.id) {
            self.gone.insert(entry.id);
        }
    }
}

#[derive(Default)]
pub struct Journal(Mutex<Pages>);

fn millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

impl Pages {
    fn prune(&mut self, now: u64) {
        let old = |e: &Entry| e.at + KEEP * 1000 < now;
        for pages in [&mut self.calm, &mut self.loud] {
            while let Some(entry) = pages.pop_front_if(|e| old(e)) {
                self.changes.remove(&entry);
            }
        }
    }

    fn add(&mut self, mut entry: Entry) {
        self.prune(entry.at);
        self.next += 1;
        entry.id = self.next;
        let (pages, max) = match entry.level >= Level::Warn {
            true => {
                self.tally.trouble += 1;
                (&mut self.loud, MAX_LOUD)
            }
            false => (&mut self.calm, MAX_CALM),
        };
        // Dieselbe Meldung immer wieder ist eine Zeile mit Zaehler.
        let same = |e: &Entry| {
            (e.level, e.area, &e.text, &e.server)
                == (entry.level, entry.area, &entry.text, &entry.server)
        };
        let recent = pages.len().saturating_sub(20);
        if let Some(found) = pages.range(recent..).position(same) {
            if let Some(old) = pages.remove(recent + found) {
                entry.times = old.times.saturating_add(1);
                self.changes.remove(&old);
            }
        }
        if pages.len() >= max {
            if let Some(old) = pages.pop_front() {
                self.changes.remove(&old);
            }
        }
        self.changes.add(&entry);
        pages.push_back(entry);
    }
}

impl Journal {
    pub fn add(&self, level: Level, area: &'static str, server: Option<GuildId>, text: &str) {
        self.add_timed(level, area, server, text, None);
    }

    fn add_timed(
        &self,
        level: Level,
        area: &'static str,
        server: Option<GuildId>,
        text: &str,
        took: Option<Duration>,
    ) {
        let now = millis();
        let mut pages = lock(&self.0);
        if level == Level::Debug && pages.detailed * 1000 <= now {
            return;
        }
        let mut text = text.replace(['\r', '\n'], " ");
        if let Some((end, _)) = text.char_indices().nth(MAX_TEXT) {
            text.truncate(end);
            text.push('…');
        }
        pages.add(Entry {
            id: 0,
            at: now,
            level,
            area,
            text,
            server: server.map(|id| id.to_string()),
            times: 1,
            took: took.map(|t| t.as_millis() as u64),
        });
    }

    /// Die neuesten zuerst.
    pub fn entries(&self) -> Vec<Entry> {
        let mut pages = lock(&self.0);
        pages.prune(millis());
        let mut all: Vec<_> = pages.calm.iter().chain(&pages.loud).cloned().collect();
        all.sort_by_key(|e| std::cmp::Reverse(e.id));
        all
    }

    /// Die neuesten Warnungen und Fehler, hoechstens `most`.
    pub fn trouble(&self, most: usize) -> Vec<Entry> {
        let mut pages = lock(&self.0);
        pages.prune(millis());
        pages.loud.iter().rev().take(most).cloned().collect()
    }

    pub fn clear(&self) {
        let mut pages = lock(&self.0);
        let Pages {
            calm,
            loud,
            changes,
            ..
        } = &mut *pages;
        for entry in calm.drain(..).chain(loud.drain(..)) {
            changes.remove(&entry);
        }
    }

    /// Uebernimmt, was vor dem letzten Neustart aufgezeichnet wurde.
    pub fn load(&self, bot: &str, db: &Connection) -> rusqlite::Result<()> {
        let mut query = db.prepare_cached(
            "SELECT id, at, level, area, text, server, times, took FROM journal
             WHERE bot = ?1 ORDER BY id",
        )?;
        let rows = query.query_map([bot], |r| {
            Ok(Entry {
                id: r.get::<_, i64>(0)? as u64,
                at: r.get::<_, i64>(1)? as u64,
                level: Level::from_number(r.get(2)?),
                area: known_area(&r.get::<_, String>(3)?),
                text: r.get(4)?,
                server: r.get(5)?,
                times: r.get(6)?,
                took: r.get::<_, Option<i64>>(7)?.map(|took| took as u64),
            })
        })?;
        let old: Vec<Entry> = rows.collect::<rusqlite::Result<_>>()?;
        let mut pages = lock(&self.0);
        // Was seit dem Start schon dazukam, bleibt das Neueste.
        let start = old.last().map_or(0, |last| last.id);
        pages.next += start;
        let Pages {
            calm,
            loud,
            changes,
            ..
        } = &mut *pages;
        changes.new = changes.new.drain().map(|id| id + start).collect();
        for entry in calm.iter_mut().chain(loud.iter_mut()) {
            entry.id += start;
        }
        for entry in old.into_iter().rev() {
            match entry.level >= Level::Warn {
                true => loud.push_front(entry),
                false => calm.push_front(entry),
            }
        }
        pages.prune(millis());
        Ok(())
    }

    /// Schreibt alles, was sich geaendert hat. Danach gilt es als gespeichert, auch wenn der
    /// Aufrufer die Aenderung noch verwirft: dann hilft `save_again`.
    pub fn save(&self, bot: &str, tx: &Transaction) -> rusqlite::Result<bool> {
        let (new, gone) = {
            let mut pages = lock(&self.0);
            let Changes { new, gone } = std::mem::take(&mut pages.changes);
            let all = pages.calm.iter().chain(&pages.loud);
            let new: Vec<_> = all.filter(|e| new.contains(&e.id)).cloned().collect();
            (new, gone)
        };
        for id in &gone {
            let query = "DELETE FROM journal WHERE bot = ?1 AND id = ?2";
            tx.prepare_cached(query)?.execute((bot, *id as i64))?;
        }
        for e in &new {
            tx.prepare_cached(
                "INSERT INTO journal VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT DO NOTHING",
            )?
            .execute(params![
                bot,
                e.id as i64,
                e.at as i64,
                e.level as i64,
                e.area,
                e.text,
                e.server,
                e.times,
                e.took.map(|took| took as i64),
            ])?;
        }
        Ok(!new.is_empty() || !gone.is_empty())
    }

    pub fn has_changes(&self) -> bool {
        let changes = &lock(&self.0).changes;
        !changes.new.is_empty() || !changes.gone.is_empty()
    }

    /// Das Speichern ging schief. Beim naechsten Mal ersetzt der ganze Stand den alten.
    pub fn save_again(&self, bot: &str, db: &Connection) {
        let mut pages = lock(&self.0);
        let Pages {
            calm,
            loud,
            changes,
            ..
        } = &mut *pages;
        for entry in calm.iter().chain(loud.iter()) {
            changes.add(entry);
        }
        // Ohne lesbare Datenbank bleibt Altes liegen, bis es dort ohnehin ablaeuft.
        let ids = db
            .prepare("SELECT id FROM journal WHERE bot = ?1")
            .and_then(|mut query| {
                let all = query.query_map([bot], |r| r.get::<_, i64>(0))?;
                all.collect::<rusqlite::Result<Vec<_>>>()
            });
        for id in ids.unwrap_or_default() {
            if !changes.new.contains(&(id as u64)) {
                changes.gone.insert(id as u64);
            }
        }
    }

    pub fn tally(&self) -> Tally {
        lock(&self.0).tally
    }

    pub fn is_detailed(&self) -> bool {
        self.detailed_until().is_some()
    }

    /// Sekunden seit 1970; `None`, wenn nur das Übliche aufgezeichnet wird.
    pub fn detailed_until(&self) -> Option<u64> {
        let until = lock(&self.0).detailed;
        (until * 1000 > millis()).then_some(until)
    }

    /// 0 schaltet wieder aus.
    pub fn set_detailed(&self, minutes: u64) {
        let until = millis() / 1000 + minutes.min(MAX_MINUTES) * 60;
        lock(&self.0).detailed = if minutes == 0 { 0 } else { until };
    }
}

/// In wessen Auftrag die laufende Aufgabe arbeitet.
#[derive(Clone)]
pub struct Here {
    journal: Arc<Journal>,
    bot: Arc<str>,
    server: Option<GuildId>,
}

tokio::task_local! {
    static HERE: Option<Here>;
}

/// Zum Weiterreichen an eine Aufgabe, die eigenstaendig weiterlaeuft.
pub fn here() -> Option<Here> {
    HERE.try_with(Clone::clone).ok().flatten()
}

impl Here {
    pub fn new(bot: &crate::manager::Bot) -> Self {
        Self {
            journal: bot.journal.clone(),
            bot: bot.id.as_str().into(),
            server: None,
        }
    }

    pub fn on(self, server: Option<GuildId>) -> Self {
        Self { server, ..self }
    }
}

pub async fn within<T>(here: Option<Here>, task: impl Future<Output = T>) -> T {
    HERE.scope(here, task).await
}

/// Ob sich Kleinigkeiten gerade lohnen, bevor jemand ihren Text baut.
pub fn is_detailed() -> bool {
    here().is_some_and(|here| here.journal.is_detailed())
}

pub fn note(level: Level, area: &'static str, text: &str) {
    record(level, area, text, None);
}

/// Ein ausgefuehrter Befehl.
pub fn command(area: &'static str, name: &str, took: Duration) {
    if let Some(here) = here() {
        lock(&here.journal.0).tally.commands += 1;
    }
    record(Level::Info, area, name, Some(took));
}

/// Eine Kleinigkeit, die nur zaehlt, solange jemand genau hinsieht.
pub fn detail(area: &'static str, text: &str, took: Duration) {
    record(Level::Debug, area, text, Some(took));
}

fn record(level: Level, area: &'static str, text: &str, took: Option<Duration>) {
    let Some(here) = here() else {
        return;
    };
    here.journal.add_timed(level, area, here.server, text, took);
    let bot = &here.bot;
    match level {
        Level::Error => tracing::error!(target: OWN, %bot, "{text}"),
        Level::Warn => tracing::warn!(target: OWN, %bot, "{text}"),
        Level::Info => tracing::debug!(target: OWN, %bot, "{text}"),
        Level::Debug if here.journal.is_detailed() => tracing::debug!(target: OWN, %bot, "{text}"),
        Level::Debug => {}
    }
}

/// Meldet, was Discord abgelehnt hat, und gibt sonst das Ergebnis weiter. `what` sagt,
/// was der Bot vorhatte.
pub fn tell<T>(area: &'static str, what: &str, done: serenity::Result<T>) -> Option<T> {
    done.map_err(|e| note(Level::Warn, area, &refused(what, &e)))
        .ok()
}

/// Satz aus Vorhaben, Antwort von Discord und, wo es einen gibt, einem Rat.
pub fn refused(what: &str, e: &serenity::Error) -> String {
    let mut text = format!("{what}: {}", describe_german(e));
    if let serenity::Error::Http(HttpError::UnsuccessfulRequest(answer)) = e {
        if let Some(advice) = advice(answer.error.code) {
            text.push_str(" – ");
            text.push_str(advice);
        }
        if is_detailed() {
            text.push_str(&format!(" [{} {}]", answer.method, path(&answer.url)));
        }
    }
    text
}

/// Die haeufigsten Fehlernummern von Discord und was dagegen hilft.
fn advice(code: isize) -> Option<&'static str> {
    Some(match code {
        10003 => "Diesen Kanal gibt es nicht mehr.",
        10008 => "Die Nachricht wurde inzwischen gelöscht.",
        10011 => "Diese Rolle gibt es nicht mehr.",
        10062 => "Der Bot hat nicht schnell genug geantwortet, Discord wartet nur drei Sekunden.",
        30005 => "Der Server hat die höchste Zahl an Rollen erreicht.",
        30013 => "Der Server hat die höchste Zahl an Kanälen erreicht.",
        40060 => "Auf diese Eingabe hat der Bot schon geantwortet, vielleicht läuft er zweimal.",
        50001 => "Der Bot sieht diesen Kanal nicht. Gib ihm dort „Kanal ansehen“.",
        50007 => "Das Mitglied nimmt keine Direktnachrichten vom Server an.",
        50013 => "Dem Bot fehlt dafür ein Recht, oder seine Rolle steht zu weit unten. „Bot prüfen“ zeigt mehr.",
        50035 => "Discord nimmt den Inhalt so nicht an, zum Beispiel eine ungültige Bildadresse.",
        _ => return None,
    })
}

/// Der Weg einer Anfrage ohne alles, was geheim ist oder auf ein Mitglied zeigt.
fn path(url: &str) -> String {
    let url = url.split('?').next().unwrap_or_default();
    let path = url.split_once("/api/").map_or("", |(_, path)| path);
    let parts: Vec<_> = path.split('/').collect();
    let clean = parts.iter().enumerate().map(|(i, part)| {
        let before = |n: usize| i.checked_sub(n).and_then(|at| parts.get(at)).copied();
        let secret = matches!(before(2), Some("webhooks" | "interactions"));
        let member = matches!(
            before(1),
            Some("members" | "users" | "bans" | "voice-states")
        );
        match (secret || member) && *part != "@me" {
            true => "…",
            false => part,
        }
    });
    format!("/{}", clean.collect::<Vec<_>>().join("/"))
}

/// Zu welchem Modul eine Zeile gehoert, nach der Datei, aus der sie kommt.
fn area_of(target: &str) -> &'static str {
    let file = target.strip_prefix("bot_manager::discord::");
    match file.and_then(|f| f.split("::").next()).unwrap_or_default() {
        "cases" | "moderation" => "moderation",
        "panels" | "reaction" => "reaction",
        "rooms" | "recording" => "voice",
        "sticky" | "custom" => "custom",
        "music" => "music",
        "giveaway" => "giveaway",
        "welcome" => "welcome",
        "automod" => "automod",
        "logs" => "logs",
        "protection" => "protection",
        "tickets" => "tickets",
        "applications" => "applications",
        "modmail" => "modmail",
        "backup" => "backup",
        "levels" => "levels",
        "community" => "community",
        "stats" => "stats",
        "events" => "events",
        "economy" => "economy",
        "games" => "games",
        "cards" => "cards",
        "feeds" => "feeds",
        "translate" => "translate",
        "ai" => "ai",
        "adventure" => "adventure",
        "pets" => "pets",
        "fishing" => "fishing",
        "channels" => "channels",
        "temproles" => "temproles",
        "daily" => "daily",
        "confess" => "confess",
        "bump" => "bump",
        "privacy" => "privacy",
        _ => "",
    }
}

impl Level {
    fn from_number(n: i64) -> Self {
        match n {
            0 => Self::Debug,
            1 => Self::Info,
            2 => Self::Warn,
            _ => Self::Error,
        }
    }
}

/// Der Name aus der Datenbank als fester Text. Was es nicht mehr gibt, steht ohne Modul da.
fn known_area(name: &str) -> &'static str {
    let more = ["custom", "privacy", "backup"];
    let all = MODULES.iter().chain(&more);
    all.copied().find(|area| *area == name).unwrap_or_default()
}

/// Schreibt mehrere Protokolle in einem Schritt.
pub fn save_all(db: &mut Connection, books: &[(String, Arc<Journal>)]) -> rusqlite::Result<()> {
    let changed: Vec<_> = books.iter().filter(|(_, b)| b.has_changes()).collect();
    if changed.is_empty() {
        return Ok(());
    }
    let mut write = || {
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        for (bot, book) in &changed {
            book.save(bot, &tx)?;
        }
        tx.commit()
    };
    let done = write();
    if done.is_err() {
        for (bot, book) in &changed {
            book.save_again(bot, db);
        }
    }
    done
}

type Books = HashMap<String, Weak<Journal>>;
static BOOKS: LazyLock<Mutex<Books>> = LazyLock::new(Mutex::default);
static PROGRAM: LazyLock<Arc<Journal>> = LazyLock::new(Arc::default);

/// Meldungen ohne Bot: Datenbank, Sicherung, Anmeldung, Post.
pub fn program() -> &'static Arc<Journal> {
    &PROGRAM
}

/// Ab jetzt landen auch die Zeilen der Konsole zu diesem Bot in seinem Protokoll.
pub fn follow(bot: &crate::manager::Bot) {
    let mut books = lock(&BOOKS);
    books.retain(|_, book| book.strong_count() > 0);
    books.insert(bot.id.clone(), Arc::downgrade(&bot.journal));
}

/// Liest bei der Konsole mit.
pub struct Collector;

#[derive(Default)]
struct Line {
    bot: Option<String>,
    text: String,
}

impl Visit for Line {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        match field.name() {
            "message" => self.text = format!("{value:?}"),
            "bot" => self.bot = Some(format!("{value:?}")),
            _ => {}
        }
    }
}

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Collector {
    fn on_event(&self, event: &tracing::Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) {
        let meta = event.metadata();
        let level = match *meta.level() {
            tracing::Level::ERROR => Level::Error,
            tracing::Level::WARN => Level::Warn,
            tracing::Level::INFO => Level::Info,
            _ => return,
        };
        // Nie etwas aus den Bibliotheken, deren Zeilen koennten ein Token enthalten.
        if meta.target() == OWN || !meta.target().starts_with("bot_manager") {
            return;
        }
        let mut line = Line::default();
        event.record(&mut line);
        let area = area_of(meta.target());
        let Some(bot) = line.bot else {
            return PROGRAM.add(level, area, None, &line.text);
        };
        let book = lock(&BOOKS).get(&bot).and_then(Weak::upgrade);
        if let Some(book) = book {
            let server = here().and_then(|here| here.server);
            book.add(level, area, server, &line.text);
        }
    }
}

#[cfg(test)]
mod tests {
    use tracing_subscriber::layer::SubscriberExt;

    use super::*;
    use crate::manager::Bot;

    fn texts(journal: &Journal) -> Vec<String> {
        journal.entries().into_iter().map(|e| e.text).collect()
    }

    #[test]
    fn repeats_are_counted_and_everyday_lines_never_push_out_errors() {
        let journal = Journal::default();
        for _ in 0..3 {
            journal.add(Level::Warn, "levels", None, "Kein Recht");
        }
        assert_eq!(journal.entries()[0].times, 3);
        assert_eq!(journal.entries().len(), 1);
        // Anderer Server, andere Zeile.
        journal.add(Level::Warn, "levels", Some(GuildId::new(5)), "Kein Recht");
        assert_eq!(journal.entries().len(), 2);
        for i in 0..2 * MAX_CALM {
            journal.add(Level::Info, "", None, &format!("Befehl {i}"));
        }
        let all = journal.entries();
        assert_eq!(all.len(), MAX_CALM + 2);
        assert_eq!(all[0].text, format!("Befehl {}", 2 * MAX_CALM - 1));
        assert!(all.iter().any(|e| e.times == 3));
        assert_eq!(journal.tally().trouble, 4);
        journal.clear();
        assert!(journal.entries().is_empty());
    }

    #[test]
    fn details_are_only_kept_on_request() {
        let journal = Journal::default();
        journal.add(Level::Debug, "", None, "vorher");
        journal.set_detailed(100_000);
        let until = journal.detailed_until().unwrap();
        assert!(until <= millis() / 1000 + MAX_MINUTES * 60);
        journal.add(Level::Debug, "", None, "dabei");
        journal.set_detailed(0);
        journal.add(Level::Debug, "", None, "nachher");
        assert_eq!(texts(&journal), ["dabei"]);
    }

    #[test]
    fn old_and_long_entries_are_cut() {
        let mut pages = Pages::default();
        let entry = |at| Entry {
            id: 0,
            at,
            level: Level::Info,
            area: "",
            text: at.to_string(),
            server: None,
            times: 1,
            took: None,
        };
        pages.add(entry(1));
        pages.add(entry(2 + KEEP * 1000));
        assert_eq!(pages.calm.len(), 1);
        let journal = Journal::default();
        journal.add(Level::Info, "", None, &"ä\n".repeat(MAX_TEXT));
        let text = &texts(&journal)[0];
        assert_eq!(text.chars().count(), MAX_TEXT + 1);
        assert!(!text.contains('\n'));
    }

    #[test]
    fn console_lines_reach_the_right_journal() {
        let (one, two) = (Bot::for_test(&[]), Bot::for_test(&[]));
        follow(&one);
        follow(&two);
        let subscriber = tracing_subscriber::registry().with(Collector);
        tracing::subscriber::with_default(subscriber, || {
            tracing::warn!(target: "bot_manager::discord::cases", bot = %one.id, "Eins");
            tracing::warn!(target: "serenity::http", bot = %one.id, "Geheim");
            tracing::debug!(target: "bot_manager", bot = %one.id, "Klein");
            tracing::warn!(target: OWN, bot = %one.id, "Schon da");
            tracing::info!(target: "bot_manager::state", "Programm {}", one.id);
        });
        let all = one.journal.entries();
        assert_eq!(all.len(), 1);
        assert_eq!((all[0].text.as_str(), all[0].area), ("Eins", "moderation"));
        assert!(two.journal.entries().is_empty());
        assert!(texts(program()).contains(&format!("Programm {}", one.id)));
    }

    #[tokio::test]
    async fn notes_belong_to_the_running_task() {
        let bot = Bot::for_test(&[]);
        note(Level::Info, "", "niemand");
        let here = Here::new(&bot).on(Some(GuildId::new(5)));
        let task = async {
            note(Level::Info, "music", "jemand");
            // Auch eine eigene Aufgabe gehoert noch dazu.
            let later = within(super::here(), async { note(Level::Warn, "", "später") });
            tokio::spawn(later).await.unwrap();
        };
        within(Some(here), task).await;
        let all = bot.journal.entries();
        assert_eq!(all.len(), 2);
        assert!(all.iter().all(|e| e.server.as_deref() == Some("5")));
    }

    #[test]
    fn addresses_hide_secrets_and_members() {
        for (url, wanted) in [
            ("channels/7/messages", "/v10/channels/7/messages"),
            (
                "webhooks/7/aW50ZXJhY3Rpb24/messages/@original?wait=true",
                "/v10/webhooks/7/…/messages/@original",
            ),
            (
                "interactions/7/geheim/callback",
                "/v10/interactions/7/…/callback",
            ),
            (
                "guilds/5/members/99/roles/3",
                "/v10/guilds/5/members/…/roles/3",
            ),
            ("guilds/5/members/@me", "/v10/guilds/5/members/@me"),
            ("users/99", "/v10/users/…"),
        ] {
            assert_eq!(path(&format!("https://discord.com/api/v10/{url}")), wanted);
        }
        assert_eq!(path("https://example.com/geheim"), "/");
    }
}
