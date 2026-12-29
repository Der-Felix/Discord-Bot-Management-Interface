//! Wiedergabe eines Servers: Warteschlange, Wiederholung, Playlists und „Jetzt läuft“.

use super::{
    audio::{Audio, Effects, Playable, Sound, BITRATE},
    load, search,
    sources::{self, Entry, Titled},
    upload, AHEAD,
};
use crate::discord::{speak_in, tr};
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
    tracks::{PlayMode, Track, TrackHandle},
    Call, Event, EventContext, EventHandler, Songbird, TrackEvent,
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
/// So lange bleibt es nach `/stop` still.
const STOPPED: Duration = Duration::from_secs(3600);
const REMEMBER: usize = 50;
const INTRO_PAUSE: Duration = Duration::from_secs(30);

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
    pub dj: Option<RoleId>,
    pub playlists: BTreeMap<String, Playlist>,
    pub autoplay: bool,
    /// Hier bleibt der Bot dauerhaft.
    pub home: Option<Home>,
    /// Mitglied und Name des Sounds, der beim Betreten läuft.
    pub intros: BTreeMap<u64, String>,
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Home {
    pub channel: ChannelId,
    /// Läuft, wenn sonst nichts läuft.
    pub link: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Playlist {
    /// Fehlt, wenn dessen Daten gelöscht wurden.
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

/// Zustand der laufenden Verbindung.
#[derive(Default)]
struct Run {
    /// Steigt mit jeder Verbindung. Aufgaben einer älteren Verbindung hören damit auf.
    session: u64,
    repeat: Repeat,
    /// Noch nicht geladene Titel, sie folgen nach der Warteschlange.
    pending: VecDeque<Entry>,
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
}

#[derive(Default)]
pub struct Player {
    pub(super) effects: Arc<Effects>,
    pub(super) settings: Mutex<Settings>,
    /// Die nächste Verbindung soll auch hören, für Aufnahmen.
    pub hear: AtomicBool,
    run: Mutex<Run>,
    wake: Notify,
}

/// Angaben zu einem Titel der Warteschlange.
pub(super) struct Item {
    pub title: String,
    pub entry: Entry,
    pub user: Option<UserId>,
    pub length: Option<Duration>,
    pub votes: Mutex<HashSet<UserId>>,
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
        Self {
            effects: Arc::new(Effects::load(saved.sound)),
            settings: Mutex::new(saved.settings),
            ..Self::default()
        }
    }

    pub fn refresh(&self) {
        self.wake.notify_one();
    }

    /// Beginnt von vorn und liefert die Nummer der neuen Verbindung.
    fn reset(&self) -> u64 {
        let mut run = lock(&self.run);
        *run = Run {
            session: run.session + 1,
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

    pub(super) fn queue_later(&self, entries: impl IntoIterator<Item = Entry>) {
        lock(&self.run).pending.extend(entries);
        self.refresh();
    }

    /// Ein Wunsch aus dem Dashboard.
    pub(super) fn wish(&self, entry: Entry) {
        let mut run = lock(&self.run);
        run.pending.push_back(entry);
        (run.refilled, run.notice) = (None, None);
        self.refresh();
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
        lock(&self.run).pending.iter().cloned().collect()
    }

    /// Beim Zurückschalten auf Original darf songbird keine angebrochenen
    /// Pakete verwerfen. Erst der nächste Titel kann wieder direkt durchlaufen.
    pub(super) async fn update_sound(&self, call: &SharedCall) {
        for (index, track) in call.lock().await.queue().current_queue().iter().enumerate() {
            let _ = track.set_volume(self.effects.playback_gain(index == 0));
        }
    }

    pub async fn set_repeat(&self, call: &SharedCall, name: &str) -> &'static str {
        let repeat = {
            let mut run = lock(&self.run);
            run.repeat = run.repeat.choose(name);
            run.repeat
        };
        for track in call.lock().await.queue().current_queue() {
            apply_repeat(&track, repeat);
        }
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
                run.pending.push_back(track.data::<Item>().entry.clone());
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
            let title = label(run.pending.get(index)?);
            if !meant(&title) {
                return None;
            }
            run.pending.remove(index);
            title
        };
        self.refresh();
        Some(title)
    }

    pub(super) fn home(&self) -> Option<Home> {
        lock(&self.settings).home.clone()
    }

    /// Beendet die Wiedergabe, ohne den Kanal zu verlassen.
    pub(super) async fn clear(&self, call: &SharedCall) {
        {
            let mut run = lock(&self.run);
            run.repeat = Repeat::Off;
            run.pending.clear();
            run.played.clear();
            // Nicht sofort das Radio wieder starten.
            run.refilled = Some(Instant::now() + STOPPED);
        }
        call.lock().await.queue().stop();
        self.refresh();
    }

    /// Radio des Dauerbetriebs, das für einen gewünschten Titel Platz macht.
    pub(super) fn is_filler(&self, item: &Item) -> bool {
        let home = self.home().and_then(|h| h.link);
        item.user.is_none() && home.is_some_and(|l| l == item.entry.link)
    }

    /// Beendet die Wiedergabe und verlässt den Kanal.
    pub async fn leave(&self, voice: &Songbird, guild: GuildId) {
        // Zuerst zurücksetzen, sonst reiht die Wiederholung alles wieder ein.
        self.reset();
        if let Some(call) = voice.get(guild) {
            call.lock().await.queue().stop();
        }
        let _ = voice.remove(guild).await;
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
        owner: UserId,
        manager: bool,
        mut tracks: Vec<Entry>,
    ) -> Result<usize, String> {
        let mut settings = lock(&self.settings);
        match settings.playlists.get(name) {
            Some(old) if old.owner != Some(owner) && !manager => {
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
        let list = Playlist {
            owner: Some(owner),
            tracks,
        };
        settings.playlists.insert(name.to_owned(), list);
        Ok(count)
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
    let current = match voice.get(guild) {
        Some(call) => call.lock().await.current_channel(),
        None => None,
    };
    if current.is_some_and(|c| c.0.get() != channel.get()) {
        return Err(tr("Ich spiele bereits in einem anderen Sprachkanal."));
    }
    let player = bot.store().music.get(guild);
    let join = voice.join(guild, channel);
    let Ok(Ok(call)) = tokio::time::timeout(Duration::from_secs(20), join).await else {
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
    let link = Link {
        ctx: ctx.clone(),
        voice,
        call: call.clone(),
        guild,
        player,
        session,
    };
    let language = bot.store().language.get(guild);
    tokio::spawn(speak_in(language, link.clone().feed()));
    tokio::spawn(speak_in(language, link.watch()));
    Ok(call)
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

/// Reiht einen Titel ein und liefert die Länge der Warteschlange.
pub(super) fn add(
    ctx: &Context,
    shared: &SharedCall,
    call: &mut Call,
    player: &Arc<Player>,
    track: Titled,
    ready: Playable,
    user: Option<UserId>,
) -> usize {
    {
        let mut run = lock(&player.run);
        run.played.push_back(track.entry.clone());
        if run.played.len() > REMEMBER {
            run.played.pop_front();
        }
        if user.is_some() {
            run.refilled = None;
        }
    }
    let item = Arc::new(Item {
        title: track.title,
        entry: track.entry,
        user,
        length: ready.length,
        votes: Mutex::default(),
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
        {
            let mut run = lock(&self.player.run);
            // Was sofort endet (etwa ein beendeter Livestream), liefe sonst im Kreis.
            let empty = state.play_time < Duration::from_secs(1);
            if empty || item.dropped.load(Relaxed) || run.repeat != Repeat::Queue {
                return None;
            }
            if !run.pending.is_empty() {
                run.pending.push_back(item.entry.clone());
                return None;
            }
        }
        let call = self.call.upgrade()?;
        let ready = item
            .audio
            .clone()
            .prepare(&self.player.effects)
            .await
            .ok()?;
        let track = Titled {
            audio: item.audio.clone(),
            title: item.title.clone(),
            entry: item.entry.clone(),
        };
        let mut guard = call.lock().await;
        add(
            &self.ctx,
            &call,
            &mut guard,
            &self.player,
            track,
            ready,
            item.user,
        );
        None
    }
}

/// Eine bestehende Verbindung samt allem, was ihre Aufgaben brauchen.
#[derive(Clone)]
struct Link {
    ctx: Context,
    voice: Arc<Songbird>,
    call: SharedCall,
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
        let (link, autoplay) = {
            let settings = lock(&self.player.settings);
            let link = settings.home.as_ref().and_then(|h| h.link.clone());
            (link, settings.autoplay)
        };
        let played = {
            let mut run = lock(&self.player.run);
            let now = Instant::now();
            if run.refilled.is_some_and(|at| now < at + REFILL) {
                return;
            }
            run.refilled = Some(now);
            run.played.clone()
        };
        let entry = match (link, played.back()) {
            (Some(link), _) => Entry::new(link),
            (None, Some(last)) if autoplay => {
                let found = sources::youtube_search(&related(&last.title), 15).await;
                match similar(found.unwrap_or_default(), &played) {
                    Some(entry) => entry,
                    None => return,
                }
            }
            _ => return,
        };
        let mut run = lock(&self.player.run);
        // Inzwischen kann jemand etwas gewünscht haben.
        if run.session == self.session && run.pending.is_empty() {
            run.pending.push_back(entry);
        }
    }

    /// Lädt die übrigen Titel von Playlists nach und nach.
    async fn feed(self) {
        let Ok(client) = super::client() else {
            return;
        };
        let scope = upload::scope(self.ctx.cache.current_user().id, self.guild);
        let mut failures = 0;
        while self.is_current() {
            let waiting = self.call.lock().await.queue().len();
            let next = match waiting < AHEAD {
                true => lock(&self.player.run).pending.pop_front(),
                false => None,
            };
            let Some(entry) = next else {
                if waiting == 0 {
                    self.refill().await;
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
                continue;
            };
            let mut entries = VecDeque::from([entry]);
            let found = load(&client, &scope, &mut entries).await;
            {
                let mut run = lock(&self.player.run);
                if run.session != self.session {
                    return;
                }
                for entry in entries.into_iter().rev() {
                    run.pending.push_front(entry);
                }
            }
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
                    failures += 1;
                    lock(&self.player.run).notice = Some(text);
                    if failures >= MAX_FAILURES {
                        failures = 0;
                        lock(&self.player.run).pending.clear();
                    }
                    continue;
                }
            };
            failures = 0;
            let mut call = self.call.lock().await;
            if !self.is_current() {
                return;
            }
            // Ein Wunsch wartet nicht auf das Ende des Radios, es hört nie auf.
            let home = self.player.home().and_then(|h| h.link);
            let radio = call.queue().current().filter(|t| {
                self.player.is_filler(&t.data::<Item>()) && home.as_ref() != Some(&track.entry.link)
            });
            add(
                &self.ctx,
                &self.call,
                &mut call,
                &self.player,
                track,
                ready,
                None,
            );
            if let Some(radio) = radio {
                let _ = radio.stop();
            }
        }
    }

    /// Pflegt „Jetzt läuft“ und verlässt den Kanal, wenn niemand mehr zuhört.
    async fn watch(self) {
        let mut panel = Panel::default();
        let mut alone: Option<Instant> = None;
        while self.is_current() {
            let channel = self.call.lock().await.current_channel();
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

    async fn show(&self, panel: &mut Panel) {
        let queue = self.call.lock().await.queue().current_queue();
        let (channel, fresh, repeat, next, waiting) = {
            let mut run = lock(&self.player.run);
            if run.session == self.session {
                run.now = queue.first().map(|t| t.data::<Item>().title.clone());
            }
            (
                run.channel,
                std::mem::take(&mut run.fresh),
                run.repeat,
                run.pending.front().map(label),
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
    async fn stop_keeps_the_radio_quiet_until_the_next_wish() {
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
        assert_eq!(player.save_playlist("party", a, false, tracks()), Ok(1));
        assert!(player.save_playlist("party", b, false, tracks()).is_err());
        assert_eq!(player.save_playlist("party", b, true, tracks()), Ok(1));
        lock(&player.settings).intros.insert(7, "airhorn".into());
        lock(&player.settings).dj = Some(RoleId::new(9));

        let json = serde_json::to_string(&players.save()).unwrap();
        let players = Players::load(serde_json::from_str(&json).unwrap());
        let player = players.get(GuildId::new(1));
        let settings = lock(&player.settings).clone();
        assert_eq!(settings.playlists["party"].tracks, tracks());
        assert_eq!(settings.dj, Some(RoleId::new(9)));
        // Ein zweites Betreten kurz danach bleibt still.
        assert_eq!(player.intro(UserId::new(7)).as_deref(), Some("airhorn"));
        assert_eq!(player.intro(UserId::new(7)), None);
        assert_eq!(player.intro(UserId::new(8)), None);
    }

    fn track(name: &str) -> Track {
        let mut entry = Entry::new(name);
        entry.title = name.into();
        let item = Item {
            title: name.into(),
            entry,
            user: None,
            length: None,
            votes: Mutex::default(),
            audio: Audio::File(name.into()),
            position: Arc::default(),
            dropped: AtomicBool::new(false),
        };
        // Der Inhalt spielt hier keine Rolle, ohne Verbindung läuft nichts.
        Track::new_with_data(vec![0u8; 64].into(), Arc::new(item))
    }

    async fn queue(names: &[&str]) -> SharedCall {
        let mut call = Call::standalone(GuildId::new(1), UserId::new(1));
        for name in names {
            call.enqueue_with_preload(track(name), None);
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
        player.queue_later(["d", "e"].map(Entry::new));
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
        player.queue_later(["e", "f"].map(Entry::new));
        assert_eq!(player.shuffle(&call).await, 5);
        assert_eq!(titles(&call).await, ["a"]);
        let mut links: Vec<_> = player.pending().into_iter().map(|e| e.link).collect();
        links.sort();
        assert_eq!(links, ["b", "c", "d", "e", "f"]);

        let empty = queue(&[]).await;
        assert_eq!(Player::default().shuffle(&empty).await, 0);
    }

    #[test]
    fn a_new_connection_forgets_the_old_run() {
        let player = Player::default();
        let first = player.reset();
        player.queue_later([Entry::new("x")]);
        assert_eq!(player.pending().len(), 1);
        let second = player.reset();
        assert!(!player.is_current(first) && player.is_current(second));
        assert!(player.pending().is_empty());
    }
}
