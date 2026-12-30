//! Wiedergabe eines Servers: Warteschlange, Wiederholung, Playlists und „Jetzt läuft“.

use super::{
    audio::{Audio, Effects, Playable, Sound, BITRATE},
    cookies::{Login, Owner},
    load,
    rights::{Rights, MAX_DJS},
    search,
    sources::{self, Entry, Titled},
    upload, AHEAD,
};
use crate::discord::{speak_in, tr, Store};
use crate::{
    discord::{no_mentions, shorten},
    manager::{lock, Bot},
};
use rand::seq::SliceRandom;
use serde::{Deserialize, Serialize};
use serenity::{
    all::{
        ButtonStyle, Cache, ChannelId, Context, CreateActionRow, CreateButton, CreateMessage,
        EditMessage, GuildId, MessageId, RoleId, UserId,
    },
    async_trait,
};
use songbird::{
    driver::Bitrate,
    events::context_data::DisconnectReason,
    tracks::{PlayMode, Track, TrackHandle},
    Call, CoreEvent, Event, EventContext, EventHandler, Songbird, TrackEvent,
};
use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
        Arc, Mutex, Weak,
    },
    time::{Duration, Instant},
};
use tokio::sync::{Mutex as AsyncMutex, Notify};

/// So lange bleibt der Bot ohne Zuhörer im Kanal.
const ALONE: Duration = Duration::from_secs(60);
const TICK: Duration = Duration::from_secs(5);
/// Abstand der Aktualisierungen, solange nur die Zeit weiterläuft.
const PROGRESS: Duration = Duration::from_secs(10);
/// So viele Titel einer Liste dürfen in Folge scheitern.
const MAX_FAILURES: usize = 10;
const MAX_PLAYLISTS: usize = 50;
const MAX_TRACKS: usize = 500;
/// Abstand, in dem Radio oder Autoplay höchstens nachlegen.
const REFILL: Duration = Duration::from_secs(20);
const REMEMBER: usize = 50;
const INTRO_PAUSE: Duration = Duration::from_secs(30);
/// Pausen vor jedem neuen Versuch nach einem Abbruch, in Sekunden. Die erste lässt Discord
/// Zeit zu melden, dass jemand den Bot entfernt hat.
const RETRIES: [u64; 9] = [3, 5, 10, 20, 30, 40, 60, 60, 60];
/// So lange braucht Discord, um den alten Platz im Kanal freizugeben.
const GAP: Duration = Duration::from_millis(1500);
const JOIN_TIME: Duration = Duration::from_secs(20);

pub(super) type SharedCall = Arc<AsyncMutex<Call>>;

/// Dazu die Verbindung zu Discord, solange der Bot läuft. Das Dashboard steuert darüber.
#[derive(Default)]
pub struct Players(Mutex<HashMap<GuildId, Arc<Player>>>, Mutex<Option<Context>>);

impl Players {
    pub fn save(&self) -> Vec<(GuildId, Saved)> {
        let all = lock(&self.0);
        all.iter().map(|(g, p)| (*g, p.save())).collect()
    }

    pub fn load(data: Vec<(GuildId, Saved)>) -> Self {
        let all = data
            .into_iter()
            .map(|(g, s)| (g, Arc::new(Player::load(s))));
        Self(Mutex::new(all.collect()), Mutex::default())
    }

    pub fn about(&self, guild: GuildId, user: UserId) -> Vec<String> {
        let Some(player) = lock(&self.0).get(&guild).cloned() else {
            return vec![];
        };
        let own = lock(&player.settings);
        let mut all = vec![];
        if let Some(name) = own.intros.get(&user.get()) {
            all.push(say!(
                "Sound beim Betreten: {name}" | "Sound on joining: {name}"
            ));
        }
        for (name, list) in own.playlists.iter().filter(|(_, l)| l.owner == Some(user)) {
            all.push(say!(
                "Playlist „{name}“ mit {} Titeln" | "Playlist \"{name}\" with {} titles",
                list.tracks.len()
            ));
        }
        all
    }

    /// Playlists bleiben dem Server erhalten, nur ohne den Namen dahinter.
    pub fn forget(&self, guild: GuildId, user: UserId) {
        let Some(player) = lock(&self.0).get(&guild).cloned() else {
            return;
        };
        let mut own = lock(&player.settings);
        own.intros.remove(&user.get());
        for list in own.playlists.values_mut() {
            list.owner = list.owner.filter(|owner| *owner != user);
        }
    }

    pub fn people(&self, guild: GuildId) -> Vec<UserId> {
        let Some(player) = lock(&self.0).get(&guild).cloned() else {
            return vec![];
        };
        let own = lock(&player.settings);
        let intros = own.intros.keys().filter(|id| **id > 0);
        let intros = intros.map(|id| UserId::new(*id));
        intros
            .chain(own.playlists.values().filter_map(|l| l.owner))
            .collect()
    }

    pub fn forget_guild(&self, guild: GuildId) {
        lock(&self.0).remove(&guild);
    }

    pub fn guilds(&self) -> Vec<GuildId> {
        lock(&self.0).keys().copied().collect()
    }

    pub fn set_live(&self, ctx: Option<Context>) {
        *lock(&self.1) = ctx;
    }

    pub(super) fn live(&self) -> Option<Context> {
        lock(&self.1).clone()
    }

    pub fn get(&self, guild: GuildId) -> Arc<Player> {
        lock(&self.0).entry(guild).or_default().clone()
    }

    pub(super) fn homes(&self) -> Vec<(GuildId, ChannelId)> {
        let all = lock(&self.0);
        let homes = all
            .iter()
            .filter_map(|(g, p)| Some((*g, p.home()?.channel)));
        homes.collect()
    }

    /// Titel, der gerade läuft. Bei mehreren Servern immer vom selben.
    pub fn playing(&self) -> Option<String> {
        let all = lock(&self.0);
        let now = all
            .iter()
            .filter_map(|(g, p)| Some((*g, lock(&p.run).now.clone()?)));
        now.min_by_key(|(g, _)| *g)
            .map(|(_, title)| title.replace('`', ""))
    }

    /// Beendet die Begleitaufgaben, sie räumen dabei ihre Nachrichten auf.
    pub fn close(&self) {
        for player in lock(&self.0).values() {
            player.reset();
            player.use_standard();
        }
    }
}

/// Was einen Neustart übersteht.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    sound: Sound,
    settings: Settings,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Settings {
    /// So hieß es, als es nur eine Rolle gab. `Player::load` übernimmt sie.
    #[serde(skip_serializing)]
    dj: Option<RoleId>,
    pub djs: Vec<RoleId>,
    pub rights: Rights,
    /// Damit beginnt jede neue Wiedergabe. Ohne ihn bleibt der letzte Klang.
    pub standard: Option<Sound>,
    pub playlists: BTreeMap<String, Playlist>,
    pub autoplay: bool,
    /// Hier bleibt der Bot dauerhaft.
    pub home: Option<Home>,
    /// Mitglied und Name des Sounds, der beim Betreten läuft.
    pub intros: BTreeMap<u64, String>,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub(super) struct Home {
    pub channel: ChannelId,
    /// Läuft, wenn sonst nichts läuft.
    pub link: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Playlist {
    /// Fehlt, wenn dessen Daten gelöscht wurden oder die Liste aus dem Dashboard kommt.
    pub owner: Option<UserId>,
    pub tracks: Vec<Entry>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Repeat {
    #[default]
    Off,
    Track,
    Queue,
}

impl Repeat {
    pub const NAMES: [&'static str; 3] = ["aus", "titel", "warteschlange"];

    /// Ohne gültigen Namen geht es eine Stufe weiter (Schaltfläche).
    fn choose(self, name: &str) -> Self {
        let next = Self::NAMES.iter().position(|n| *n == name);
        match next.unwrap_or((self as usize + 1) % 3) {
            0 => Self::Off,
            1 => Self::Track,
            _ => Self::Queue,
        }
    }

    pub fn name(self) -> &'static str {
        Self::NAMES[self as usize]
    }

    pub fn describe(self) -> &'static str {
        match self {
            Self::Off => tr("➡️ Wiederholung aus"),
            Self::Track => tr("🔂 Titel wird wiederholt"),
            Self::Queue => tr("🔁 Warteschlange wird wiederholt"),
        }
    }
}

/// Warum ein Titel läuft. Ohne Wunsch geht es nur weiter, solange das eingeschaltet ist.
#[derive(Clone, Debug, PartialEq)]
enum Reason {
    Wish,
    /// Für die nächste Runde vorgemerkt. Ein Ausschalten der Schleife nimmt ihn zurück.
    Repeat,
    /// Autoplay hat ihn ausgesucht.
    Autoplay,
    /// Er stammt vom Link des Dauerbetriebs.
    Home(String),
}

/// Noch nicht geladener Titel.
#[derive(Clone, Debug, PartialEq)]
struct Next {
    entry: Entry,
    reason: Reason,
}

impl Next {
    /// Von selbst nachgelegt, um Stille zu füllen. Titel aus der Liste des Dauerbetriebs
    /// gehören nicht dazu, die laden im Voraus.
    fn fills_silence(&self) -> bool {
        match &self.reason {
            Reason::Wish | Reason::Repeat => false,
            Reason::Autoplay => true,
            Reason::Home(link) => self.entry.link == *link && self.entry.item.is_none(),
        }
    }
}

/// Was gerade ohne Wunsch laufen darf.
struct Fillers {
    home: Option<String>,
    autoplay: bool,
    repeat: bool,
}

impl Fillers {
    fn allow(&self, reason: &Reason) -> bool {
        match reason {
            Reason::Wish => true,
            Reason::Repeat => self.repeat,
            Reason::Autoplay => self.autoplay,
            Reason::Home(link) => self.home.as_ref() == Some(link),
        }
    }
}

/// Zustand der laufenden Verbindung.
#[derive(Default)]
struct Run {
    /// Steigt mit jeder Verbindung. Aufgaben einer älteren Verbindung hören damit auf.
    session: u64,
    /// Steigt mit jeder Verbindung und jedem Stopp. Was vorher zu laden begann, zählt nicht mehr.
    round: u64,
    repeat: Repeat,
    /// Noch nicht geladene Titel, sie folgen nach der Warteschlange.
    pending: VecDeque<Next>,
    /// So viele Titel sind zu Ende und kommen wegen der Wiederholung gleich zurück.
    returning: usize,
    /// In dieser Runde hat schon jemand etwas mit `/play` gestartet.
    started: bool,
    /// Nach einem ausdrücklichen Stopp erst bei einem neuen Wunsch wieder nachlegen.
    stopped: bool,
    /// Textkanal für Meldungen und „Jetzt läuft“.
    channel: Option<ChannelId>,
    /// Laufender Titel für die Aktivität des Bots.
    now: Option<String>,
    /// „Jetzt läuft“ unten im Kanal neu senden.
    fresh: bool,
    /// Nur für einen Begrüßungssound da.
    guest: bool,
    intros: HashMap<UserId, Instant>,
    /// Zuletzt gespielte Titel, damit Autoplay nichts wiederholt.
    played: VecDeque<Entry>,
    /// Wann zuletzt von selbst nachgelegt wurde.
    refilled: Option<Instant>,
    /// Warum der letzte Titel nicht lief, fürs Dashboard.
    notice: Option<String>,
    /// Die Verbindung zu diesem Kanal ist abgebrochen, `Link::recover` stellt sie wieder her.
    lost: Option<ChannelId>,
}

impl Run {
    /// Reiht hinter den Wünschen ein, aber vor allem, was nur die Stille füllt.
    fn insert(&mut self, reason: &Reason, entries: impl IntoIterator<Item = Entry>) {
        let wish = |next: &Next| next.reason == Reason::Wish;
        let at = self.pending.iter().rposition(wish).map_or(0, |i| i + 1);
        let rest = self.pending.split_off(at);
        self.pending.extend(entries.into_iter().map(|entry| Next {
            entry,
            reason: reason.clone(),
        }));
        self.pending.extend(rest);
    }

    /// Es wartet kein Wunsch, und es kommt auch kein Titel zurück.
    fn is_idle(&self) -> bool {
        self.returning == 0
            && self
                .pending
                .iter()
                .all(|n| !matches!(n.reason, Reason::Wish | Reason::Repeat))
    }
}

#[derive(Default)]
pub struct Player {
    pub(super) effects: Arc<Effects>,
    pub(super) settings: Mutex<Settings>,
    /// Die nächste Verbindung soll auch hören, für Aufnahmen.
    pub hear: AtomicBool,
    run: Mutex<Run>,
    wake: Notify,
    /// Immer nur ein Beitritt, sonst verwirft der zweite die Titel des ersten.
    joining: AsyncMutex<()>,
}

/// Angaben zu einem Titel der Warteschlange.
pub(super) struct Item {
    pub title: String,
    pub entry: Entry,
    pub user: Option<UserId>,
    pub length: Option<Duration>,
    pub votes: Mutex<HashSet<UserId>>,
    /// Mit wessen Cookies er geladen wurde.
    pub login: Option<Login>,
    reason: Reason,
    /// Der Link des Dauerbetriebs selbst, kein Titel aus einer Liste dahinter.
    radio: bool,
    audio: Audio,
    position: Arc<AtomicU64>,
    /// Entfernt oder defekt, kommt bei Wiederholung nicht zurück.
    dropped: AtomicBool,
}

impl Item {
    pub fn position(&self) -> Duration {
        Duration::from_millis(self.position.load(Relaxed))
    }
}

/// Entfernt einen Titel endgültig aus der Wiedergabe.
fn discard(track: &TrackHandle) {
    track.data::<Item>().dropped.store(true, Relaxed);
    let _ = track.stop();
}

impl Player {
    fn save(&self) -> Saved {
        Saved {
            sound: self.effects.save(),
            settings: lock(&self.settings).clone(),
        }
    }

    fn load(saved: Saved) -> Self {
        let Saved {
            sound,
            mut settings,
        } = saved;
        if let Some(old) = settings.dj.take() {
            if settings.djs.is_empty() {
                settings.djs.push(old);
            }
        }
        settings.djs.truncate(MAX_DJS);
        Self {
            effects: Arc::new(Effects::load(settings.standard.unwrap_or(sound))),
            settings: Mutex::new(settings),
            ..Self::default()
        }
    }

    pub(super) fn standard(&self) -> Option<Sound> {
        lock(&self.settings).standard
    }

    /// Nach der Wiedergabe gilt wieder der Klang des Servers. Was jemand davor schon für die
    /// nächste einstellt, bleibt so erhalten.
    fn use_standard(&self) {
        if let Some(sound) = self.standard() {
            self.effects.set(sound);
        }
    }

    /// Der neue Standard gilt sofort, außer es läuft gerade etwas.
    pub(super) fn set_standard(&self, sound: Option<Sound>) {
        let changed = {
            let mut settings = lock(&self.settings);
            std::mem::replace(&mut settings.standard, sound) != sound
        };
        if changed && lock(&self.run).now.is_none() {
            self.use_standard();
        }
    }

    /// Der Kanal, zu dem die Verbindung gerade fehlt.
    pub(super) fn lost(&self) -> Option<ChannelId> {
        lock(&self.run).lost
    }

    /// Merkt einen Abbruch. `false`: Er betrifft eine Verbindung, die es nicht mehr gibt.
    fn lose(&self, session: u64, channel: ChannelId) -> bool {
        {
            let mut run = lock(&self.run);
            if run.session != session {
                return false;
            }
            if run.lost.is_none() {
                run.lost = Some(channel);
            }
        }
        self.refresh();
        true
    }

    /// Wieder verbunden. `false`: Inzwischen hat jemand gestoppt.
    fn found(&self, session: u64) -> bool {
        let mut run = lock(&self.run);
        let current = run.session == session;
        if current {
            run.lost = None;
        }
        current
    }

    pub fn refresh(&self) {
        self.wake.notify_one();
    }

    /// Beginnt von vorn und liefert die Nummer der neuen Verbindung.
    fn reset(&self) -> u64 {
        let mut run = lock(&self.run);
        *run = Run {
            session: run.session + 1,
            round: run.round + 1,
            intros: std::mem::take(&mut run.intros),
            ..Run::default()
        };
        self.refresh();
        run.session
    }

    fn is_current(&self, session: u64) -> bool {
        lock(&self.run).session == session
    }

    /// Meldungen und „Jetzt läuft“ erscheinen ab jetzt in diesem Kanal.
    pub fn announce_in(&self, channel: ChannelId, fresh: bool) {
        let mut run = lock(&self.run);
        run.channel = Some(channel);
        run.fresh |= fresh;
        self.refresh();
    }

    /// Der Rest einer Liste, deren erster Titel schon mit `add` eingereiht ist. Hat seither
    /// jemand gestoppt, bleibt auch der Rest weg.
    pub(super) fn queue_later(&self, entries: impl IntoIterator<Item = Entry>) {
        let mut run = lock(&self.run);
        if run.started {
            run.insert(&Reason::Wish, entries);
        }
        self.refresh();
    }

    /// Wünsche, die der Player selbst lädt: aus dem Dashboard oder eine Playlist.
    pub(super) fn wish(&self, entries: impl IntoIterator<Item = Entry>) {
        let mut run = lock(&self.run);
        run.insert(&Reason::Wish, entries);
        run.stopped = false;
        (run.refilled, run.notice) = (None, None);
        self.refresh();
    }

    fn fillers(&self) -> Fillers {
        let repeat = self.repeat() == Repeat::Queue;
        let settings = lock(&self.settings);
        Fillers {
            repeat,
            home: settings.home.as_ref().and_then(|h| h.link.clone()),
            autoplay: settings.autoplay,
        }
    }

    /// Entfernt wartende Titel, die seit dem Abschalten von Autoplay oder Dauerbetrieb
    /// niemand mehr will. Der laufende Titel darf zu Ende spielen.
    fn tidy(&self, call: &Call) {
        let fillers = self.fillers();
        lock(&self.run)
            .pending
            .retain(|next| fillers.allow(&next.reason));
        call.queue().modify_queue(|queue| {
            let mut index = 1;
            while index < queue.len() {
                if fillers.allow(&queue[index].data::<Item>().reason) {
                    index += 1;
                } else if let Some(track) = queue.remove(index) {
                    discard(&track);
                }
            }
        });
    }

    /// Nimmt den nächsten wartenden Titel und merkt sich die Runde dazu.
    fn advance(&self) -> Option<(Next, u64)> {
        let mut run = lock(&self.run);
        let next = run.pending.pop_front()?;
        Some((next, run.round))
    }

    /// Ob ein Titel noch in die Warteschlange mit `loaded` Titeln gehört. Während er lädt,
    /// kann jemand stoppen, Autoplay abschalten oder sich etwas wünschen.
    fn fits(&self, next: &Next, round: u64, loaded: usize) -> bool {
        let allowed = self.fillers().allow(&next.reason);
        let run = lock(&self.run);
        let free = !next.fills_silence() || (loaded == 0 && run.is_idle());
        allowed && free && run.round == round
    }

    /// Legt zurück, was sich hinter einem Eintrag noch verbirgt.
    fn unfold(&self, reason: &Reason, round: u64, entries: VecDeque<Entry>) {
        let mut run = lock(&self.run);
        if run.round != round {
            return;
        }
        if *reason != Reason::Wish {
            // Inzwischen kann sich jemand etwas gewünscht haben.
            return run.insert(reason, entries);
        }
        for entry in entries.into_iter().rev() {
            let reason = Reason::Wish;
            run.pending.push_front(Next { entry, reason });
        }
    }

    /// Beginnt nachzulegen, wenn es still ist. Liefert die Runde und die letzten Titel.
    fn start_refill(&self) -> Option<(u64, VecDeque<Entry>)> {
        let mut run = lock(&self.run);
        let now = Instant::now();
        // Für einen Begrüßungssound kommt der Bot nicht zum Musikmachen.
        if run.stopped
            || run.guest
            || !run.is_idle()
            || run.refilled.is_some_and(|at| now < at + REFILL)
        {
            return None;
        }
        run.refilled = Some(now);
        Some((run.round, run.played.clone()))
    }

    /// Reiht ein, was die Suche nach Nachschub ergab, wenn das noch jemand will.
    fn fill(&self, next: Next, round: u64) {
        if self.fits(&next, round, 0) {
            lock(&self.run).pending.push_back(next);
        }
    }

    /// Hält fest, dass ein Titel zu Ende ist. `true`: Er kommt gleich zurück, danach muss
    /// `returned` folgen.
    fn ended(&self, item: &Item, round: u64, time: Duration) -> bool {
        let mut run = lock(&self.run);
        // Was sofort endet (etwa ein beendeter Livestream), liefe sonst im Kreis.
        let empty = time < Duration::from_secs(1);
        // Der Dauerbetrieb legt selbst nach und stünde sonst den Wünschen im Weg.
        let home = matches!(item.reason, Reason::Home(_));
        if run.round != round
            || run.repeat != Repeat::Queue
            || empty
            || home
            || item.dropped.load(Relaxed)
        {
            return false;
        }
        if !run.pending.is_empty() {
            run.pending.push_back(Next {
                entry: item.entry.clone(),
                reason: Reason::Repeat,
            });
            return false;
        }
        run.returning += 1;
        true
    }

    /// Ob der Titel aus `ended` immer noch zurückkommen soll.
    fn returned(&self, round: u64) -> bool {
        let mut run = lock(&self.run);
        if run.round != round {
            return false;
        }
        run.returning = run.returning.saturating_sub(1);
        run.repeat == Repeat::Queue
    }

    pub(super) fn repeat(&self) -> Repeat {
        lock(&self.run).repeat
    }

    pub(super) fn notice(&self) -> Option<String> {
        lock(&self.run).notice.clone()
    }

    pub(super) fn autoplay(&self) -> bool {
        lock(&self.settings).autoplay
    }

    pub(super) fn set_autoplay(&self, on: bool) {
        lock(&self.settings).autoplay = on;
    }

    pub(super) fn pending(&self) -> Vec<Entry> {
        let run = lock(&self.run);
        run.pending.iter().map(|next| next.entry.clone()).collect()
    }

    /// Beim Zurückschalten auf Original darf songbird keine angebrochenen
    /// Pakete verwerfen. Erst der nächste Titel kann wieder direkt durchlaufen.
    pub(super) async fn update_sound(&self, call: &SharedCall) {
        for (index, track) in call.lock().await.queue().current_queue().iter().enumerate() {
            let _ = track.set_volume(self.effects.playback_gain(index == 0));
        }
    }

    pub async fn set_repeat(&self, call: &SharedCall, name: &str) -> &'static str {
        // Zuerst sperren: Sonst gilt bei zwei Änderungen zugleich hier die eine und in der
        // Warteschlange die andere, und ein Titel liefe trotz „aus“ im Kreis.
        let call = call.lock().await;
        let repeat = {
            let mut run = lock(&self.run);
            run.repeat = run.repeat.choose(name);
            run.repeat
        };
        for track in call.queue().current_queue() {
            apply_repeat(&track, repeat);
        }
        self.tidy(&call);
        self.refresh();
        repeat.describe()
    }

    /// Mischt alles außer dem laufenden Titel und liefert die Anzahl.
    pub async fn shuffle(&self, call: &SharedCall) -> usize {
        let call = call.lock().await;
        let mut run = lock(&self.run);
        let count = call.queue().modify_queue(|queue| {
            if run.pending.is_empty() {
                let start = 1.min(queue.len());
                let rest = &mut queue.make_contiguous()[start..];
                rest.shuffle(&mut rand::rng());
                return rest.len();
            }
            // Auch die schon geladenen Titel sollen sich über die ganze Liste verteilen.
            for track in queue.split_off(1.min(queue.len())) {
                let item = track.data::<Item>();
                run.pending.push_back(Next {
                    entry: item.entry.clone(),
                    reason: item.reason.clone(),
                });
                discard(&track);
            }
            run.pending.make_contiguous().shuffle(&mut rand::rng());
            run.pending.len()
        });
        self.refresh();
        count
    }

    /// Entfernt den Titel mit dieser Nummer aus `/queue` und liefert seinen Namen.
    /// Steht dort inzwischen ein anderer als `expected`, bleibt er.
    pub async fn remove(
        &self,
        call: &SharedCall,
        number: usize,
        expected: Option<&str>,
    ) -> Option<String> {
        let meant = |title: &str| expected.is_none_or(|e| e == title);
        let call = call.lock().await;
        let loaded = call.queue().len();
        let title = if (1..loaded).contains(&number) {
            let track = call.queue().current_queue().into_iter().nth(number)?;
            if !meant(&track.data::<Item>().title) {
                return None;
            }
            call.queue().dequeue(number)?;
            discard(&track);
            track.data::<Item>().title.clone()
        } else {
            let index = number.checked_sub(loaded.max(1))?;
            let mut run = lock(&self.run);
            let title = label(&run.pending.get(index)?.entry);
            if !meant(&title) {
                return None;
            }
            run.pending.remove(index);
            title
        };
        self.refresh();
        Some(title)
    }

    /// Wer den geladenen Titel mit dieser Nummer aus `/queue` gewünscht hat.
    pub(super) async fn wished_by(&self, call: &SharedCall, number: usize) -> Option<UserId> {
        let queue = call.lock().await.queue().current_queue();
        queue.get(number)?.data::<Item>().user
    }

    pub(super) fn home(&self) -> Option<Home> {
        lock(&self.settings).home.clone()
    }

    pub(super) fn resume_radio(&self) {
        let mut run = lock(&self.run);
        run.stopped = false;
        run.refilled = None;
    }

    /// Beendet die Wiedergabe, ohne den Kanal zu verlassen.
    pub(super) async fn clear(&self, call: &SharedCall) {
        let call = call.lock().await;
        {
            let mut run = lock(&self.run);
            // Was gerade lädt, darf danach nicht doch noch anfangen.
            run.round += 1;
            run.returning = 0;
            run.started = false;
            run.repeat = Repeat::Off;
            run.pending.clear();
            run.played.clear();
            run.stopped = true;
            run.refilled = None;
        }
        call.queue().stop();
        self.use_standard();
        self.refresh();
    }

    /// Radio des Dauerbetriebs, das für einen gewünschten Titel Platz macht.
    pub(super) fn is_filler(&self, item: &Item) -> bool {
        item.radio
    }

    /// Beendet die Wiedergabe und verlässt den Kanal.
    pub async fn leave(&self, voice: &Songbird, guild: GuildId) {
        // Zuerst zurücksetzen, sonst reiht die Wiederholung alles wieder ein.
        self.reset();
        if let Some(call) = voice.get(guild) {
            call.lock().await.queue().stop();
        }
        let _ = voice.remove(guild).await;
        self.use_standard();
    }

    /// Sound beim Betreten, höchstens alle 30 Sekunden je Mitglied.
    pub fn intro(&self, user: UserId) -> Option<String> {
        let name = lock(&self.settings).intros.get(&user.get())?.clone();
        let mut run = lock(&self.run);
        run.intros.retain(|_, at| at.elapsed() < INTRO_PAUSE);
        if run.intros.contains_key(&user) {
            return None;
        }
        run.intros.insert(user, Instant::now());
        Some(name)
    }

    /// Speichert eine Playlist. Fremde Listen ersetzt nur, wer `manager` ist.
    pub(super) fn save_playlist(
        &self,
        name: &str,
        owner: Option<UserId>,
        manager: bool,
        mut tracks: Vec<Entry>,
    ) -> Result<usize, String> {
        let mut settings = lock(&self.settings);
        match settings.playlists.get(name) {
            Some(old) if old.owner != owner && !manager => {
                return Err(
                    tr("Diese Playlist gehört jemand anderem. Wähle einen anderen Namen.").into(),
                )
            }
            None if settings.playlists.len() >= MAX_PLAYLISTS => {
                return Err(say!(
                    "Höchstens {MAX_PLAYLISTS} Playlists je Server."
                        | "At most {MAX_PLAYLISTS} playlists per server."
                ))
            }
            _ => {}
        }
        tracks.truncate(MAX_TRACKS);
        let count = tracks.len();
        let list = Playlist { owner, tracks };
        settings.playlists.insert(name.to_owned(), list);
        Ok(count)
    }

    /// Alles aus der Warteschlange samt laufendem Titel, zum Speichern.
    pub(super) async fn whole_queue(&self, call: Option<&SharedCall>) -> Vec<Entry> {
        let mut tracks = vec![];
        if let Some(call) = call {
            let queue = call.lock().await.queue().current_queue();
            tracks.extend(queue.iter().map(|t| t.data::<Item>().entry.clone()));
        }
        tracks.extend(self.pending());
        tracks
    }
}

fn apply_repeat(track: &TrackHandle, repeat: Repeat) {
    // Einen Livestream von vorn zu spielen ergibt keinen Sinn.
    let whole = matches!(track.data::<Item>().audio, Audio::File(_));
    let _ = match repeat {
        Repeat::Track if whole => track.enable_loop(),
        _ => track.disable_loop(),
    };
}

/// Titel in Listen, ohne Zeichen, die die Darstellung stören.
pub(super) fn label(entry: &Entry) -> String {
    let text = match entry.title.trim() {
        "" => &entry.link,
        title => title,
    };
    format!("`{}`", shorten(&text.replace(['`', '\n', '\r'], " "), 60))
}

/// Mitglieder im Kanal, die keine Bots sind.
pub fn listeners(cache: &Cache, guild: GuildId, channel: ChannelId) -> Vec<UserId> {
    let Some(guild) = cache.guild(guild) else {
        return vec![];
    };
    let is_bot = |user: &UserId, state: &serenity::all::VoiceState| {
        let member = state.member.as_ref().or_else(|| guild.members.get(user));
        member.is_some_and(|m| m.user.bot)
    };
    let here = guild
        .voice_states
        .iter()
        .filter(|(user, state)| state.channel_id == Some(channel) && !is_bot(user, state));
    here.map(|(user, _)| *user).collect()
}

/// Verbindet den Bot mit dem Kanal, wenn er frei ist. `guest`: nur für einen Sound.
pub async fn connect(
    ctx: &Context,
    bot: &Bot,
    guild: GuildId,
    channel: ChannelId,
    guest: bool,
) -> Result<SharedCall, &'static str> {
    let voice = songbird::get(ctx)
        .await
        .ok_or(tr("Musik ist nicht verfügbar."))?;
    let player = bot.store().music.get(guild);
    let own = player.clone();
    let _turn = own.joining.lock().await;
    let old = voice.get(guild);
    if let (Some(call), Some(lost)) = (&old, player.lost()) {
        // Die Verbindung kommt gerade zurück. Ein zweiter Beitritt würfe die Titel weg.
        if lost != channel {
            return Err(tr("Ich spiele bereits in einem anderen Sprachkanal."));
        }
        if !guest {
            lock(&player.run).guest = false;
        }
        return Ok(call.clone());
    }
    let current = match &old {
        Some(call) => call.lock().await.current_channel(),
        None => None,
    };
    if current.is_some_and(|c| c.0.get() != channel.get()) {
        return Err(tr("Ich spiele bereits in einem anderen Sprachkanal."));
    }
    if let Some(call) = old.filter(|_| current.is_none()) {
        // Jemand hat den Bot gerade aus dem Kanal entfernt. Die Titel von vorher liefen
        // sonst in der neuen Verbindung weiter.
        player.reset();
        call.lock().await.queue().stop();
        player.use_standard();
    }
    let join = voice.join(guild, channel);
    let Ok(Ok(call)) = tokio::time::timeout(JOIN_TIME, join).await else {
        player.leave(&voice, guild).await;
        return Err(tr(
            "Ich kann dem Sprachkanal nicht beitreten. Bitte prüfe meine Rechte.",
        ));
    };
    if current.is_some() {
        if !guest {
            lock(&player.run).guest = false;
        }
        return Ok(call);
    }
    {
        let mut call = call.lock().await;
        call.set_bitrate(Bitrate::Bits(BITRATE));
        let hear = player.hear.load(Relaxed);
        if call.is_deaf() == hear {
            let _ = call.deafen(!hear).await;
        }
    }
    let session = player.reset();
    lock(&player.run).guest = guest;
    let watcher = Broken {
        player: player.clone(),
        session,
    };
    call.lock()
        .await
        .add_global_event(CoreEvent::DriverDisconnect.into(), watcher);
    let link = Link {
        ctx: ctx.clone(),
        store: bot.store(),
        voice,
        call: call.clone(),
        owner: Owner::new(&bot.id, guild),
        guild,
        player,
        session,
    };
    let language = bot.store().language.get(guild);
    tokio::spawn(speak_in(language, link.clone().feed()));
    tokio::spawn(speak_in(language, link.watch()));
    Ok(call)
}

/// Merkt, wenn die Verbindung zum Sprachkanal abreißt.
struct Broken {
    player: Arc<Player>,
    session: u64,
}

/// Ob niemand diese Trennung wollte. Songbird hat es dann selbst schon mehrmals versucht.
fn is_broken(reason: Option<&DisconnectReason>) -> bool {
    !matches!(
        reason,
        None | Some(DisconnectReason::Requested | DisconnectReason::AttemptDiscarded)
    )
}

#[async_trait]
impl EventHandler for Broken {
    async fn act(&self, event: &EventContext<'_>) -> Option<Event> {
        let EventContext::DriverDisconnect(data) = event else {
            return None;
        };
        if !self.player.is_current(self.session) {
            // Gehört zu einer Wiedergabe von früher.
            return Some(Event::Cancel);
        }
        if is_broken(data.reason.as_ref()) {
            tracing::info!("Sprachverbindung abgebrochen: {:?}", data.reason);
            let channel = ChannelId::new(data.channel_id.0.get());
            self.player.lose(self.session, channel);
        }
        None
    }
}

/// Verlässt den Kanal nach einem Begrüßungssound wieder.
pub(super) struct LeaveAfter {
    pub voice: Arc<Songbird>,
    pub guild: GuildId,
    pub player: Arc<Player>,
}

#[async_trait]
impl EventHandler for LeaveAfter {
    async fn act(&self, _: &EventContext<'_>) -> Option<Event> {
        if lock(&self.player.run).guest {
            self.player.leave(&self.voice, self.guild).await;
        }
        None
    }
}

/// Reiht einen gewünschten Titel ein und liefert die Länge der Warteschlange.
pub(super) fn add(
    ctx: &Context,
    shared: &SharedCall,
    call: &mut Call,
    player: &Arc<Player>,
    track: Titled,
    ready: Playable,
    user: Option<UserId>,
) -> usize {
    let origin = Origin {
        user,
        reason: Reason::Wish,
        radio: false,
    };
    enqueue(ctx, shared, call, player, track, ready, origin)
}

/// Woher ein geladener Titel kommt.
struct Origin {
    user: Option<UserId>,
    reason: Reason,
    radio: bool,
}

fn enqueue(
    ctx: &Context,
    shared: &SharedCall,
    call: &mut Call,
    player: &Arc<Player>,
    track: Titled,
    ready: Playable,
    origin: Origin,
) -> usize {
    let round = {
        let mut run = lock(&player.run);
        run.played.push_back(track.entry.clone());
        if run.played.len() > REMEMBER {
            run.played.pop_front();
        }
        if origin.user.is_some() {
            run.refilled = None;
            run.started = true;
            run.stopped = false;
        }
        run.round
    };
    let item = Arc::new(Item {
        title: track.title,
        entry: track.entry,
        user: origin.user,
        length: ready.length,
        votes: Mutex::default(),
        login: track.login,
        reason: origin.reason,
        radio: origin.radio,
        audio: track.audio,
        position: ready.position,
        dropped: AtomicBool::new(false),
    });
    let track = Track::new_with_data(ready.input, item).volume(player.effects.gain());
    let handle = call.enqueue_with_preload(track, None);
    apply_repeat(&handle, lock(&player.run).repeat);
    for event in [TrackEvent::Error, TrackEvent::End] {
        let watcher = Finished {
            event,
            ctx: ctx.clone(),
            call: Arc::downgrade(shared),
            player: player.clone(),
            round,
        };
        let _ = handle.add_event(Event::Track(event), watcher);
    }
    player.refresh();
    call.queue().len()
}

/// Meldet Fehler und reiht Titel bei Wiederholung der Warteschlange wieder ein.
struct Finished {
    event: TrackEvent,
    ctx: Context,
    call: Weak<AsyncMutex<Call>>,
    player: Arc<Player>,
    /// Runde, in der der Titel eingereiht wurde.
    round: u64,
}

#[async_trait]
impl EventHandler for Finished {
    async fn act(&self, event: &EventContext<'_>) -> Option<Event> {
        let EventContext::Track([(state, handle), ..]) = event else {
            return None;
        };
        let item = handle.data::<Item>();
        self.player.refresh();
        if self.event == TrackEvent::Error {
            item.dropped.store(true, Relaxed);
            let text = say!(
                "⚠️ {} konnte nicht abgespielt werden (Link nicht erreichbar oder Format nicht unterstützt)." | "⚠️ {} could not be played (link unreachable or format not supported).",
                item.title
            );
            let channel = {
                let mut run = lock(&self.player.run);
                run.notice = Some(text.clone());
                run.channel?
            };
            let message = CreateMessage::new()
                .content(text)
                .allowed_mentions(no_mentions());
            crate::journal::tell(
                "music",
                "Meldung im Textkanal",
                channel.send_message(&self.ctx, message).await,
            );
            return None;
        }
        if !self.player.ended(&item, self.round, state.play_time) {
            return None;
        }
        let ready = item.audio.clone().prepare(&self.player.effects).await;
        let Some(call) = self.call.upgrade() else {
            self.player.returned(self.round);
            return None;
        };
        // Unter der Sperre zählen: Dazwischen soll niemand die Warteschlange für leer halten.
        let mut guard = call.lock().await;
        let wanted = self.player.returned(self.round);
        let ready = ready.ok().filter(|_| wanted)?;
        let track = Titled {
            audio: item.audio.clone(),
            title: item.title.clone(),
            entry: item.entry.clone(),
            login: item.login,
        };
        enqueue(
            &self.ctx,
            &call,
            &mut guard,
            &self.player,
            track,
            ready,
            Origin {
                user: item.user,
                reason: Reason::Repeat,
                radio: false,
            },
        );
        None
    }
}

/// Eine bestehende Verbindung samt allem, was ihre Aufgaben brauchen.
#[derive(Clone)]
struct Link {
    ctx: Context,
    store: Arc<Store>,
    voice: Arc<Songbird>,
    call: SharedCall,
    owner: Owner,
    guild: GuildId,
    player: Arc<Player>,
    session: u64,
}

impl Link {
    fn is_current(&self) -> bool {
        self.player.is_current(self.session)
    }

    /// Legt bei leerer Warteschlange das Radio oder einen ähnlichen Titel nach.
    async fn refill(&self) {
        let fillers = self.player.fillers();
        let Some((round, played)) = self.player.start_refill() else {
            return;
        };
        let (entry, reason) = match (fillers.home, played.back()) {
            (Some(link), _) => {
                // Das Radio gehört in seinen Kanal, nicht dorthin, wo jemand den Bot gerade hat.
                let channel = self.call.lock().await.current_channel();
                let home = self.player.home().map(|h| h.channel.get());
                if channel.map(|c| c.0.get()) != home {
                    return;
                }
                (Entry::new(link.clone()), Reason::Home(link))
            }
            (None, Some(last)) if fillers.autoplay => {
                let found = sources::youtube_search(self.owner, &related(&last.title), 15).await;
                match similar(found.unwrap_or_default(), &played) {
                    Some(entry) => (entry, Reason::Autoplay),
                    None => return,
                }
            }
            _ => return,
        };
        self.player.fill(Next { entry, reason }, round);
    }

    /// Lädt die übrigen Titel von Playlists nach und nach.
    async fn feed(self) {
        let Ok(client) = super::client() else {
            return;
        };
        let scope = upload::scope(self.ctx.cache.current_user().id, self.guild);
        // Getrennt für Wünsche und für das, was von selbst läuft.
        let mut failures = [0; 2];
        while self.is_current() {
            let waiting = {
                let call = self.call.lock().await;
                self.player.tidy(&call);
                call.queue().len()
            };
            let next = match waiting < AHEAD {
                true => self.player.advance(),
                false => None,
            };
            let Some((next, round)) = next else {
                if waiting == 0 {
                    self.refill().await;
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
                continue;
            };
            if !self.player.fits(&next, round, waiting) {
                continue;
            }
            let mut entries = VecDeque::from([next.entry.clone()]);
            let found = load(&client, self.owner, &scope, &mut entries).await;
            let waiting = self.call.lock().await.queue().len();
            if !self.player.fits(&next, round, waiting) {
                continue;
            }
            let home = matches!(next.reason, Reason::Home(_));
            let radio = home && next.fills_silence() && entries.is_empty();
            self.player.unfold(&next.reason, round, entries);
            let ready = match found {
                Ok(track) => {
                    let ready = track.audio.clone().prepare(&self.player.effects).await;
                    ready.map(|ready| (track, ready))
                }
                Err(e) => Err(e.text),
            };
            let (track, ready) = match ready {
                Ok(ready) => ready,
                Err(text) => {
                    let filler = next.reason != Reason::Wish;
                    let count = &mut failures[usize::from(filler)];
                    *count += 1;
                    let mut run = lock(&self.player.run);
                    run.notice = Some(text);
                    if *count >= MAX_FAILURES {
                        *count = 0;
                        // Ein totes Radio nimmt niemandem seinen Wunsch weg.
                        run.pending.retain(|n| filler && n.reason == Reason::Wish);
                    }
                    continue;
                }
            };
            failures[usize::from(next.reason != Reason::Wish)] = 0;
            let mut call = self.call.lock().await;
            if !self.player.fits(&next, round, call.queue().len()) {
                continue;
            }
            // Ein Wunsch wartet nicht auf das Ende des Radios, es hört nie auf.
            let current = call.queue().current().filter(|t| {
                next.reason == Reason::Wish && self.player.is_filler(&t.data::<Item>())
            });
            let origin = Origin {
                user: None,
                reason: next.reason,
                radio,
            };
            enqueue(
                &self.ctx,
                &self.call,
                &mut call,
                &self.player,
                track,
                ready,
                origin,
            );
            if let Some(current) = current {
                let _ = current.stop();
            }
        }
    }

    /// Pflegt „Jetzt läuft“ und verlässt den Kanal, wenn niemand mehr zuhört.
    async fn watch(self) {
        let mut panel = Panel::default();
        let mut alone: Option<Instant> = None;
        while self.is_current() {
            if let Some(channel) = self.player.lost() {
                if !self.recover(channel).await {
                    break;
                }
                continue;
            }
            let channel = self.call.lock().await.current_channel();
            if self.player.lost().is_some() {
                continue;
            }
            if !self.is_current() {
                // Inzwischen neu verbunden, das hier beträfe schon die neue Verbindung.
                break;
            }
            let Some(channel) = channel else {
                // Jemand hat den Bot aus dem Kanal entfernt.
                self.player.leave(&self.voice, self.guild).await;
                break;
            };
            let channel = ChannelId::new(channel.0.get());
            let home = self.player.home().is_some_and(|h| h.channel == channel);
            if !home && listeners(&self.ctx.cache, self.guild, channel).is_empty() {
                if alone.get_or_insert_with(Instant::now).elapsed() >= ALONE {
                    self.player.leave(&self.voice, self.guild).await;
                    break;
                }
            } else {
                alone = None;
            }
            self.show(&mut panel).await;
            tokio::select! {
                () = self.player.wake.notified() => {
                    // Mehrere Änderungen kurz hintereinander zusammenfassen.
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
                () = tokio::time::sleep(TICK) => {}
            }
        }
        panel.delete(&self.ctx).await;
    }

    /// Wartet, endet aber sofort, wenn jemand stoppt.
    async fn rest(&self, time: Duration) {
        let until = tokio::time::Instant::now() + time;
        while self.is_current() {
            tokio::select! {
                () = self.player.wake.notified() => {}
                () = tokio::time::sleep_until(until) => break,
            }
        }
    }

    /// Verbindet nach einem Abbruch neu, die Warteschlange bleibt dabei stehen. `false`: Der
    /// Bot ist nicht mehr im Kanal, weil jemand gestoppt oder ihn entfernt hat oder weil
    /// alle Versuche gescheitert sind.
    async fn recover(&self, channel: ChannelId) -> bool {
        if lock(&self.player.run).guest {
            // Für einen kurzen Begrüßungssound lohnt sich das nicht.
            self.player.leave(&self.voice, self.guild).await;
            return false;
        }
        let mut channel = channel;
        let mut removed = true;
        for pause in RETRIES {
            self.rest(Duration::from_secs(pause)).await;
            if !self.is_current() {
                return false;
            }
            // leave() sperrt den Call selbst. Die Sperre darf nicht bis in den
            // match-Arm reichen, wenn Discord den Bot inzwischen entfernt hat.
            let current = self.call.lock().await.current_channel();
            if !self.is_current() {
                return false;
            }
            match current {
                // Jemand kann den Bot inzwischen verschoben haben.
                Some(now) => channel = ChannelId::new(now.0.get()),
                // Jemand hat ihn entfernt. Nur nach einem gescheiterten Versuch sagt das nichts.
                None if removed => {
                    self.player.leave(&self.voice, self.guild).await;
                    return false;
                }
                None => {}
            }
            match self.rejoin(channel).await {
                Rejoined::Yes => {
                    if self.player.found(self.session) {
                        tracing::info!("Sprachverbindung wiederhergestellt");
                        self.player.refresh();
                        return true;
                    }
                    return false;
                }
                Rejoined::Stopped => return false,
                Rejoined::No { left } => removed = !left,
            }
        }
        let text = tr("⚠️ Die Verbindung zum Sprachkanal ist abgebrochen und kam nicht zurück. Starte die Musik mit `/play` neu.");
        let to = {
            // Im letzten Beitrittsversuch kann jemand bereits gestoppt und einen
            // neuen Titel gestartet haben. Nur die alte Verbindung beenden.
            let _turn = self.player.joining.lock().await;
            if !self.is_current() {
                return false;
            }
            let to = lock(&self.player.run).channel;
            self.player.leave(&self.voice, self.guild).await;
            lock(&self.player.run).notice = Some(text.into());
            to
        };
        if let Some(to) = to {
            let message = CreateMessage::new().content(text);
            let sent = to.send_message(&self.ctx, message).await;
            crate::journal::tell("music", "Meldung im Textkanal", sent);
        }
        false
    }

    /// Ein Versuch. Solange hält `joining` jeden anderen Beitritt auf.
    async fn rejoin(&self, channel: ChannelId) -> Rejoined {
        let _turn = self.player.joining.lock().await;
        {
            let mut call = self.call.lock().await;
            // Unter der Sperre: Nach einem Stopp darf hier nichts mehr beitreten.
            if !self.is_current() {
                return Rejoined::Stopped;
            }
            // Die alte Anmeldung kann abgelaufen sein, erst nach dem Verlassen gibt es eine neue.
            let _ = call.leave().await;
        }
        // Ohne Pause träfe die Antwort auf das Verlassen schon den neuen Beitritt.
        self.rest(GAP).await;
        let join = {
            let mut call = self.call.lock().await;
            if !self.is_current() {
                return Rejoined::Stopped;
            }
            call.join(channel).await
        };
        let done = match join {
            Ok(join) => matches!(tokio::time::timeout(JOIN_TIME, join).await, Ok(Ok(()))),
            Err(_) => false,
        };
        if done {
            return Rejoined::Yes;
        }
        let left = self.call.lock().await.current_channel().is_none();
        Rejoined::No { left }
    }

    async fn show(&self, panel: &mut Panel) {
        let queue = self.call.lock().await.queue().current_queue();
        self.remember(panel, queue.first());
        let (channel, fresh, repeat, next, waiting) = {
            let mut run = lock(&self.player.run);
            if run.session == self.session {
                run.now = queue.first().map(|t| t.data::<Item>().title.clone());
            }
            (
                run.channel,
                std::mem::take(&mut run.fresh),
                run.repeat,
                run.pending.front().map(|next| label(&next.entry)),
                run.pending.len(),
            )
        };
        let Some(channel) = channel else {
            return;
        };
        let Some(track) = queue.first() else {
            // Zwischen zwei Titeln bleibt die Nachricht stehen.
            let stale = panel.sent.is_none_or(|at| at.elapsed() >= 2 * PROGRESS);
            if waiting == 0 && (repeat == Repeat::Off || stale) {
                panel.delete(&self.ctx).await;
            }
            return;
        };
        let state = tokio::time::timeout(Duration::from_secs(1), track.get_info()).await;
        let paused = matches!(state, Ok(Ok(ref s)) if s.playing == PlayMode::Pause);
        let item = track.data::<Item>();
        let next = queue
            .get(1)
            .map(|t| t.data::<Item>().title.clone())
            .or(next);
        let more = (queue.len() - 1 + waiting).saturating_sub(1);
        let fixed = format!(
            "{} · {}{}{}",
            self.player.effects.describe(),
            repeat.describe(),
            next.map_or(String::new(), |t| say!(
                "\nAls Nächstes: {t}" | "\nUp next: {t}"
            )),
            if more > 0 {
                format!(" (+{more})")
            } else {
                String::new()
            },
        );
        let head = match item.user {
            Some(user) => say!("{} · von <@{user}>" | "{} · by <@{user}>", item.title),
            None => item.title.clone(),
        };
        // Alles außer der laufenden Zeit. Ändert sich das, wird sofort aktualisiert.
        let key = format!("{}{paused}{head}{fixed}", track.uuid());
        let due = panel.sent.is_none_or(|at| at.elapsed() >= PROGRESS);
        if !fresh && key == panel.key && (paused || !due) {
            return;
        }
        let text = format!(
            "{} **{}**\n{head}\n{}\n{fixed}",
            if paused { "⏸️" } else { "▶️" },
            if paused {
                tr("Pausiert")
            } else {
                tr("Jetzt läuft")
            },
            bar(item.position(), item.length),
        );
        panel.key = key;
        panel.sent = Some(Instant::now());
        panel.send(&self.ctx, channel, fresh, text, paused).await;
    }

    /// Trägt einen neuen Titel bei „Zuletzt gespielt“ ein. Ein Radio läuft endlos und
    /// gehört nicht dazu.
    fn remember(&self, panel: &mut Panel, track: Option<&TrackHandle>) {
        let Some(track) = track.filter(|t| panel.heard != Some(t.uuid())) else {
            return;
        };
        panel.heard = Some(track.uuid());
        let item = track.data::<Item>();
        if !item.radio {
            let entry = item.entry.clone();
            self.store.shelves.with(self.guild, |s| s.heard(entry));
        }
    }
}

enum Rejoined {
    Yes,
    /// Jemand hat gestoppt.
    Stopped,
    /// `left`: Der Bot steht in keinem Kanal, ohne dass ihn jemand entfernt hat.
    No {
        left: bool,
    },
}

/// Suchtext für Titel im selben Stil: der Interpret, sonst der ganze Titel.
fn related(title: &str) -> String {
    let title = super::song(title);
    match title.split_once(" - ") {
        Some((artist, _)) if !artist.trim().is_empty() => format!("{} music", artist.trim()),
        _ => title,
    }
}

fn similar(found: Vec<Entry>, played: &VecDeque<Entry>) -> Option<Entry> {
    use rand::seq::IteratorRandom;
    let song = |e: &Entry| super::song(&e.title).to_lowercase();
    let old: HashSet<_> = played.iter().map(song).collect();
    let links: HashSet<_> = played.iter().map(|e| &e.link).collect();
    let new = found
        .into_iter()
        .filter(|e| !links.contains(&e.link) && !old.contains(&song(e)));
    new.take(8).choose(&mut rand::rng())
}

/// Die eine „Jetzt läuft“-Nachricht einer Verbindung.
#[derive(Default)]
struct Panel {
    message: Option<(ChannelId, MessageId)>,
    /// Senden ist hier nicht möglich, z. B. wegen fehlender Rechte.
    blocked: bool,
    key: String,
    sent: Option<Instant>,
    /// Zuletzt eingetragener Titel, siehe `Link::remember`.
    heard: Option<uuid::Uuid>,
}

impl Panel {
    async fn delete(&mut self, ctx: &Context) {
        if let Some((channel, message)) = self.message.take() {
            let _ = channel.delete_message(ctx, message).await;
        }
        self.key.clear();
    }

    async fn send(
        &mut self,
        ctx: &Context,
        channel: ChannelId,
        fresh: bool,
        text: String,
        paused: bool,
    ) {
        if fresh {
            if let Some((channel, message)) = self.message.take() {
                let _ = channel.delete_message(ctx, message).await;
            }
            self.blocked = false;
        }
        if let Some((channel, id)) = self.message {
            let edit = EditMessage::new()
                .content(&text)
                .components(buttons(paused))
                .allowed_mentions(no_mentions());
            if channel.edit_message(ctx, id, edit).await.is_ok() {
                return;
            }
            // Gelöscht: Erst der nächste Titel bringt sie zurück.
            self.message = None;
            self.blocked = true;
        }
        if self.blocked {
            return;
        }
        let message = CreateMessage::new()
            .content(text)
            .components(buttons(paused))
            .allowed_mentions(no_mentions());
        match channel.send_message(ctx, message).await {
            Ok(sent) => self.message = Some((channel, sent.id)),
            Err(_) => self.blocked = true,
        }
    }
}

fn buttons(paused: bool) -> Vec<CreateActionRow> {
    use ButtonStyle::*;
    let toggle = match paused {
        true => ("resume", tr("Weiter"), Success),
        false => ("pause", tr("Pause"), Secondary),
    };
    let row = |items: &[(&str, &str, ButtonStyle)]| {
        let buttons = items.iter().map(|(key, label, style)| {
            CreateButton::new(format!("menu:{key}"))
                .label(*label)
                .style(*style)
        });
        CreateActionRow::Buttons(buttons.collect())
    };
    vec![
        row(&[
            toggle,
            ("skip", tr("Überspringen"), Secondary),
            ("loop", tr("Wiederholen"), Secondary),
            ("shuffle", tr("Mischen"), Secondary),
            ("stop", tr("Stopp"), Danger),
        ]),
        row(&[
            ("quieter", tr("Leiser"), Secondary),
            ("louder", tr("Lauter"), Secondary),
            ("tone", tr("Klang"), Secondary),
            ("sounds", tr("Soundboard"), Primary),
            ("like", tr("⭐ Merken"), Secondary),
        ]),
    ]
}

pub(super) fn clock(time: Duration) -> String {
    let s = time.as_secs();
    match s / 3600 {
        0 => format!("{}:{:02}", s / 60, s % 60),
        h => format!("{h}:{:02}:{:02}", s / 60 % 60, s % 60),
    }
}

fn bar(position: Duration, length: Option<Duration>) -> String {
    const WIDTH: usize = 18;
    let Some(length) = length.filter(|l| !l.is_zero()) else {
        return tr("🔴 Live").into();
    };
    let part = (position.as_secs_f64() / length.as_secs_f64()).min(1.0);
    let at = (part * (WIDTH - 1) as f64).round() as usize;
    format!(
        "{}🔘{} `{} / {}`",
        "▬".repeat(at),
        "▬".repeat(WIDTH - 1 - at),
        clock(position.min(length)),
        clock(length)
    )
}

/// Ziel von `/seek`: `90`, `1:30`, `1:02:03` oder relativ `+30` und `-15`.
pub(super) fn target(text: &str, now: Duration) -> Option<Duration> {
    let text = text.trim();
    let (sign, digits) = match text.as_bytes().first()? {
        b'+' => (1, &text[1..]),
        b'-' => (-1, &text[1..]),
        _ => (0, text),
    };
    let mut seconds = 0u64;
    for (i, part) in digits.split(':').enumerate() {
        if i > 2 || part.is_empty() || part.len() > 6 || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        seconds = seconds * 60 + part.parse::<u64>().ok()?;
    }
    let time = Duration::from_secs(seconds);
    Some(match sign {
        0 => time,
        1 => now + time,
        _ => now.saturating_sub(time),
    })
}

/// Verweis auf eine Datei der Bibliothek, wie ihn die Suche verwendet.
pub(super) fn local(path: &std::path::Path) -> Entry {
    let mut entry = Entry::new(format!("local://{}", search::key(path)));
    entry.title = search::label(path);
    entry
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn autoplay_finds_something_new() {
        let entry = |link: &str, title: &str| Entry {
            title: title.into(),
            ..Entry::new(link)
        };
        assert_eq!(
            related("Daft Punk - One More Time (Official Video)"),
            "Daft Punk music"
        );
        assert_eq!(related("Lofi Mix"), "Lofi Mix");
        let played = VecDeque::from([entry("a", "X - Eins (Live)")]);
        let found = vec![
            entry("a", "X"),
            entry("b", "x - eins [HD]"),
            entry("c", "X - Zwei"),
        ];
        assert_eq!(similar(found.clone(), &played).unwrap().link, "c");
        assert_eq!(similar(found[..2].to_vec(), &played), None);
    }

    #[tokio::test]
    async fn staying_survives_a_restart() {
        let player = Player::default();
        assert!(player.home().is_none());
        lock(&player.settings).home = Some(Home {
            channel: ChannelId::new(5),
            link: Some("https://radio.example/a".into()),
        });
        let saved = serde_json::to_string(&player.save()).unwrap();
        let loaded = Player::load(serde_json::from_str(&saved).unwrap());
        assert_eq!(loaded.home().unwrap().channel, ChannelId::new(5));
    }

    #[test]
    fn seek_targets() {
        let now = Duration::from_secs(100);
        let at = |text| target(text, now).map(|d| d.as_secs());
        assert_eq!(at("90"), Some(90));
        assert_eq!(at("1:30"), Some(90));
        assert_eq!(at("1:00:05"), Some(3605));
        assert_eq!(at("+30"), Some(130));
        assert_eq!(at("-15"), Some(85));
        assert_eq!(at("-500"), Some(0));
        for bad in ["", "x", "1:", "1:2:3:4", "--5", "ä", "1.5", "9999999"] {
            assert_eq!(at(bad), None, "{bad}");
        }
    }

    #[test]
    fn progress_bar_stays_in_range() {
        let s = Duration::from_secs;
        assert!(bar(s(0), Some(s(60))).starts_with('🔘'));
        assert!(bar(s(99), Some(s(60))).ends_with("🔘 `1:00 / 1:00`"));
        assert_eq!(bar(s(5), None), "🔴 Live");
        assert_eq!(clock(s(3725)), "1:02:05");
        for at in 0..=60 {
            assert_eq!(bar(s(at), Some(s(60))).matches('▬').count(), 17);
        }
    }

    #[test]
    fn repeat_cycles_and_accepts_names() {
        let mut repeat = Repeat::Off;
        for wanted in [Repeat::Track, Repeat::Queue, Repeat::Off] {
            repeat = repeat.choose("");
            assert_eq!(repeat, wanted);
        }
        assert_eq!(repeat.choose("warteschlange"), Repeat::Queue);
    }

    #[test]
    fn playlists_belong_to_their_owner_and_survive() {
        let players = Players::default();
        let player = players.get(GuildId::new(1));
        let (a, b) = (UserId::new(1), UserId::new(2));
        let tracks = || vec![Entry::new("https://a.example/1")];
        let save = |owner, manager| player.save_playlist("party", owner, manager, tracks());
        assert_eq!(save(Some(a), false), Ok(1));
        assert!(save(Some(b), false).is_err());
        assert_eq!(save(Some(b), true), Ok(1));
        lock(&player.settings).intros.insert(7, "airhorn".into());
        lock(&player.settings).djs = vec![RoleId::new(9), RoleId::new(8)];

        let json = serde_json::to_string(&players.save()).unwrap();
        let players = Players::load(serde_json::from_str(&json).unwrap());
        let player = players.get(GuildId::new(1));
        let settings = lock(&player.settings).clone();
        assert_eq!(settings.playlists["party"].tracks, tracks());
        assert_eq!(settings.djs, [RoleId::new(9), RoleId::new(8)]);
        // Ein zweites Betreten kurz danach bleibt still.
        assert_eq!(player.intro(UserId::new(7)).as_deref(), Some("airhorn"));
        assert_eq!(player.intro(UserId::new(7)), None);
        assert_eq!(player.intro(UserId::new(8)), None);
    }

    #[test]
    fn the_single_role_of_older_versions_stays_a_dj() {
        let old = serde_json::json!({"settings": {"dj": "8", "autoplay": true}});
        let player = Player::load(serde_json::from_value(old).unwrap());
        let settings = lock(&player.settings).clone();
        assert_eq!(settings.djs, [RoleId::new(8)]);
        assert_eq!(settings.rights, Rights::default());
        let saved = serde_json::to_value(player.save()).unwrap();
        assert!(saved["settings"].get("dj").is_none());
        // Mehr Rollen als erlaubt kommen auch aus der Datenbank nicht.
        let many: Vec<_> = (1..30).map(|n: u64| n.to_string()).collect();
        let many = serde_json::json!({"settings": {"djs": many}});
        let player = Player::load(serde_json::from_value(many).unwrap());
        assert_eq!(lock(&player.settings).djs.len(), MAX_DJS);
    }

    #[tokio::test]
    async fn every_playback_starts_with_the_sound_of_the_server() {
        let player = Player::default();
        let call = queue(&["a"]).await;
        player.effects.adjust("volume", "150");
        // Ohne Standard bleibt der letzte Klang.
        player.clear(&call).await;
        assert_eq!(player.effects.percent(), 150);

        let quiet = Effects::default();
        quiet.adjust("volume", "40");
        quiet.adjust("effect", "8d");
        let quiet = quiet.save();
        lock(&player.run).now = Some("a".into());
        player.set_standard(Some(quiet));
        assert_eq!(player.effects.percent(), 150, "läuft noch");
        player.clear(&call).await;
        assert_eq!(player.effects.save(), quiet);

        // Was jemand vor dem Start einstellt, gilt für die nächste Wiedergabe.
        player.effects.adjust("volume", "90");
        player.reset();
        assert_eq!(player.effects.percent(), 90);
        let saved = serde_json::to_string(&player.save()).unwrap();
        let loaded = Player::load(serde_json::from_str(&saved).unwrap());
        assert_eq!(loaded.effects.save(), quiet);
        loaded.set_standard(None);
        assert_eq!(loaded.effects.save(), quiet);
    }

    #[test]
    fn only_a_broken_connection_comes_back() {
        assert!(is_broken(Some(&DisconnectReason::Io)));
        assert!(is_broken(Some(&DisconnectReason::TimedOut)));
        assert!(is_broken(Some(&DisconnectReason::WsClosed(None))));
        for wanted in [
            None,
            Some(&DisconnectReason::Requested),
            Some(&DisconnectReason::AttemptDiscarded),
        ] {
            assert!(!is_broken(wanted));
        }
    }

    #[test]
    fn a_stop_ends_the_reconnection_for_good() {
        let player = Player::default();
        let (a, b) = (ChannelId::new(1), ChannelId::new(2));
        let session = player.reset();
        player.wish([Entry::new("x")]);
        assert!(player.lose(session, a) && player.lose(session, b));
        // Der erste Abbruch zählt, und die Warteschlange bleibt.
        assert_eq!(player.lost(), Some(a));
        assert_eq!(links(&player), ["x"]);
        assert!(player.found(session));
        assert_eq!(player.lost(), None);

        assert!(player.lose(session, a));
        player.reset();
        assert_eq!(player.lost(), None);
        // Späte Meldungen der alten Verbindung wecken nichts mehr.
        assert!(!player.lose(session, a) && !player.found(session));
        assert_eq!(player.lost(), None);
    }

    #[tokio::test]
    async fn a_stop_during_the_outage_keeps_quiet_in_a_home_channel() {
        let player = Player::default();
        stay(&player, "radio");
        let session = player.reset();
        let call = queue(&["a"]).await;
        player.lose(session, ChannelId::new(5));
        player.clear(&call).await;
        // Der Bot kommt in den Kanal zurück, spielt aber nichts.
        assert!(player.found(session));
        assert!(player.start_refill().is_none() && titles(&call).await.is_empty());
    }

    fn item(name: &str, reason: Reason) -> Item {
        let mut entry = Entry::new(name);
        entry.title = name.into();
        Item {
            title: name.into(),
            entry,
            user: None,
            length: None,
            votes: Mutex::default(),
            login: None,
            reason,
            radio: false,
            audio: Audio::File(name.into()),
            position: Arc::default(),
            dropped: AtomicBool::new(false),
        }
    }

    fn track(name: &str, reason: Reason) -> Track {
        // Der Inhalt spielt hier keine Rolle, ohne Verbindung läuft nichts.
        Track::new_with_data(vec![0u8; 64].into(), Arc::new(item(name, reason)))
    }

    fn next(link: &str, reason: Reason) -> Next {
        let entry = Entry::new(link);
        Next { entry, reason }
    }

    fn links(player: &Player) -> Vec<String> {
        player.pending().into_iter().map(|e| e.link).collect()
    }

    fn stay(player: &Player, link: &str) -> Reason {
        lock(&player.settings).home = Some(Home {
            channel: ChannelId::new(5),
            link: Some(link.into()),
        });
        Reason::Home(link.into())
    }

    async fn queue(names: &[&str]) -> SharedCall {
        let mut call = Call::standalone(GuildId::new(1), UserId::new(1));
        for name in names {
            call.enqueue_with_preload(track(name, Reason::Wish), None);
        }
        Arc::new(AsyncMutex::new(call))
    }

    async fn titles(call: &SharedCall) -> Vec<String> {
        let queue = call.lock().await.queue().current_queue();
        let titles = queue.iter().map(|t| t.data::<Item>().title.clone());
        titles.collect()
    }

    #[tokio::test]
    async fn remove_counts_loaded_and_waiting_titles_together() {
        let player = Player::default();
        let call = queue(&["a", "b", "c"]).await;
        player.wish(["d", "e"].map(Entry::new));
        // Den laufenden Titel beendet `/skip`, nicht `/remove`.
        assert_eq!(player.remove(&call, 0, None).await, None);
        assert_eq!(player.remove(&call, 5, None).await, None);
        assert_eq!(player.remove(&call, 3, None).await.as_deref(), Some("`d`"));
        assert_eq!(player.remove(&call, 1, Some("x")).await, None);
        assert_eq!(player.remove(&call, 1, None).await.as_deref(), Some("b"));
        assert_eq!(titles(&call).await, ["a", "c"]);
        assert_eq!(player.pending(), [Entry::new("e")]);
    }

    #[tokio::test]
    async fn shuffle_keeps_the_current_title_and_loses_nothing() {
        let player = Player::default();
        let call = queue(&["a", "b", "c", "d"]).await;
        assert_eq!(player.shuffle(&call).await, 3);
        let mut found = titles(&call).await;
        assert_eq!(found[0], "a");
        found.sort();
        assert_eq!(found, ["a", "b", "c", "d"]);

        // Mit wartenden Titeln mischen sich die geladenen darunter.
        player.wish(["e", "f"].map(Entry::new));
        assert_eq!(player.shuffle(&call).await, 5);
        assert_eq!(titles(&call).await, ["a"]);
        let mut links: Vec<_> = player.pending().into_iter().map(|e| e.link).collect();
        links.sort();
        assert_eq!(links, ["b", "c", "d", "e", "f"]);

        let empty = queue(&[]).await;
        assert_eq!(Player::default().shuffle(&empty).await, 0);
    }

    #[tokio::test]
    async fn nothing_follows_the_last_title_unless_switched_on() {
        let player = Player::default();
        let auto = next("a", Reason::Autoplay);
        let (round, _) = player.start_refill().unwrap();
        // Ohne Autoplay und Dauerbetrieb kommt auch ein fertiger Vorschlag nicht an.
        player.fill(auto.clone(), round);
        assert!(player.pending().is_empty());

        player.set_autoplay(true);
        player.fill(auto.clone(), round);
        assert_eq!(links(&player), ["a"]);
        // Abgeschaltet, bevor er lädt.
        player.set_autoplay(false);
        let call = queue(&["x"]).await;
        let guard = call.lock().await;
        player.tidy(&guard);
        drop(guard);
        assert!(player.pending().is_empty());
        // Abgeschaltet, während er lädt.
        assert!(!player.fits(&auto, round, 0));
        player.set_autoplay(true);
        assert!(player.fits(&auto, round, 0));
        // Inzwischen läuft schon etwas anderes.
        assert!(!player.fits(&auto, round, 1));
    }

    #[tokio::test]
    async fn a_wish_goes_before_everything_automatic() {
        let player = Player::default();
        let home = stay(&player, "liste");
        player.set_autoplay(true);
        let (round, _) = player.start_refill().unwrap();
        let radio = next("liste", home.clone());
        assert!(player.fits(&radio, round, 0));

        player.wish([Entry::new("a")]);
        assert!(!player.fits(&radio, round, 0));
        assert!(!player.fits(&next("x", Reason::Autoplay), round, 0));
        player.fill(next("x", Reason::Autoplay), round);
        assert_eq!(links(&player), ["a"]);

        // Der Rest der Radioliste folgt nach allen Wünschen, auch nach späteren.
        player.unfold(&home, round, ["1", "2"].map(Entry::new).into());
        player.wish([Entry::new("b")]);
        assert_eq!(links(&player), ["a", "b", "1", "2"]);
        // Der Rest einer gewünschten Liste bleibt an ihrer Stelle.
        let (first, round) = player.advance().unwrap();
        assert_eq!(first, next("a", Reason::Wish));
        player.unfold(&Reason::Wish, round, ["a2", "a3"].map(Entry::new).into());
        assert_eq!(links(&player), ["a2", "a3", "b", "1", "2"]);

        // Ohne Dauerbetrieb verschwindet nur, was von selbst kam.
        lock(&player.settings).home = None;
        let call = queue(&[]).await;
        let guard = call.lock().await;
        player.tidy(&guard);
        drop(guard);
        assert_eq!(links(&player), ["a2", "a3", "b"]);
    }

    #[tokio::test]
    async fn loaded_titles_of_a_removed_radio_list_do_not_start() {
        let player = Player::default();
        let home = stay(&player, "liste");
        let call = queue(&[]).await;
        let mut guard = call.lock().await;
        for (name, reason) in [("1", &home), ("2", &home), ("a", &Reason::Wish)] {
            guard.enqueue_with_preload(track(name, reason.clone()), None);
        }
        player.tidy(&guard);
        assert_eq!(guard.queue().len(), 3);
        stay(&player, "andere");
        player.tidy(&guard);
        drop(guard);
        // Der laufende Titel spielt zu Ende, der Wunsch bleibt.
        assert_eq!(titles(&call).await, ["1", "a"]);
    }

    #[tokio::test]
    async fn nothing_that_was_loading_starts_after_a_stop() {
        let player = Player::default();
        stay(&player, "radio");
        let call = queue(&["x"]).await;
        player.wish(["a", "b"].map(Entry::new));
        let (loading, round) = player.advance().unwrap();
        assert!(player.fits(&loading, round, 1));
        player.clear(&call).await;
        assert!(!player.fits(&loading, round, 0));
        player.unfold(&Reason::Wish, round, [Entry::new("a2")].into());
        // Auch der Rest einer Liste, deren erster Titel gerade noch durchkam.
        player.queue_later([Entry::new("c")]);
        assert!(player.pending().is_empty() && titles(&call).await.is_empty());
        // Auch nach langer Pause darf das Radio nicht von selbst neu starten.
        lock(&player.run).refilled = Some(Instant::now() - REFILL);
        assert!(player.start_refill().is_none());
        player.wish([Entry::new("d")]);
        let (wish, round) = player.advance().unwrap();
        assert!(player.fits(&wish, round, 0));
        assert!(player.start_refill().is_some());

        lock(&player.run).started = true;
        player.queue_later([Entry::new("e")]);
        assert_eq!(links(&player), ["e"]);
    }

    #[tokio::test]
    async fn a_title_returns_only_while_the_queue_repeats() {
        let player = Player::default();
        let call = queue(&[]).await;
        let long = Duration::from_secs(60);
        let round = lock(&player.run).round;
        let wish = item("a", Reason::Wish);
        assert!(!player.ended(&wish, round, long));
        player.set_repeat(&call, "titel").await;
        assert!(!player.ended(&wish, round, long));

        player.set_repeat(&call, "warteschlange").await;
        assert!(!player.ended(&wish, round, Duration::ZERO));
        assert!(!player.ended(&item("r", Reason::Home("r".into())), round, long));
        // Solange er zurückkommt, ist die Warteschlange nicht wirklich leer.
        assert!(player.ended(&wish, round, long));
        assert!(player.start_refill().is_none());
        assert!(player.returned(round));
        assert!(player.start_refill().is_some());

        // Abgeschaltet oder gestoppt, während er neu lädt.
        assert!(player.ended(&wish, round, long));
        player.set_repeat(&call, "aus").await;
        assert!(!player.returned(round));
        player.set_repeat(&call, "warteschlange").await;
        assert!(player.ended(&wish, round, long));
        player.clear(&call).await;
        player.set_repeat(&call, "warteschlange").await;
        assert!(!player.returned(round) && !player.ended(&wish, round, long));

        // Wartet noch etwas, stellt er sich hinten an.
        let round = lock(&player.run).round;
        player.wish([Entry::new("b")]);
        assert!(!player.ended(&wish, round, long));
        assert_eq!(links(&player), ["b", "a"]);
        player.set_repeat(&call, "aus").await;
        assert_eq!(links(&player), ["b"]);
    }

    #[test]
    fn a_greeting_never_starts_the_radio() {
        let player = Player::default();
        stay(&player, "radio");
        player.reset();
        lock(&player.run).guest = true;
        assert!(player.start_refill().is_none());
        lock(&player.run).guest = false;
        assert!(player.start_refill().is_some());
    }

    /// Ein Link aus einem YouTube-Mix meint das Video, nicht die endlose Liste dahinter.
    #[test]
    fn a_video_from_a_mix_is_a_single_title() {
        use super::super::{library, parse_url};
        for link in [
            "https://www.youtube.com/watch?v=aqz-KE-bpKQ&list=RDaqz-KE-bpKQ&start_radio=1",
            "https://www.youtube.com/watch?list=RDMM&index=4&v=aqz-KE-bpKQ",
            "https://music.youtube.com/watch?v=aqz-KE-bpKQ&list=RDAMVMaqz-KE-bpKQ",
            "https://youtu.be/aqz-KE-bpKQ?list=RDaqz-KE-bpKQ",
        ] {
            let found = library::identify(&parse_url(link).unwrap());
            let video = library::Item::Youtube("aqz-KE-bpKQ".into());
            assert_eq!(found, Ok(Some(video)), "{link}");
        }
    }

    #[test]
    fn a_new_connection_forgets_the_old_run() {
        let player = Player::default();
        let first = player.reset();
        player.wish([Entry::new("x")]);
        assert_eq!(player.pending().len(), 1);
        let second = player.reset();
        assert!(!player.is_current(first) && player.is_current(second));
        assert!(player.pending().is_empty());
    }
}
