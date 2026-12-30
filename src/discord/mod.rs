//! Anbindung an Discord ueber serenity.

pub(crate) mod actions;
mod adventure;
mod ai;
mod applications;
mod automod;
mod backup;
mod basic;
mod bump;
mod card;
mod cards;
mod cases;
mod channels;
pub(crate) mod checkup;
mod community;
mod confess;
mod custom;
pub(crate) use custom::registered as custom_commands;
mod daily;
mod economy;
mod english;
mod events;
pub(crate) mod feeds;
mod fishing;
mod games;
mod giveaway;
pub(crate) mod kit;
mod language;
pub(crate) use language::{
    is_german, local, localized, or_default, speak, speak_in, spoken, tr, within, Language,
};
mod levels;
mod logs;
mod manage;
mod menu;
mod moderation;
mod modmail;
mod music;
mod net;
pub(crate) use music::{cookies, logins, parse_source, probe, remote, sounds, Probe};
pub(crate) use rank::Rank;
mod panels;
mod pets;
mod poll;
pub mod presence;
mod privacy;
pub(crate) mod profile;
mod protection;
mod rank;
mod reaction;
mod recording;
mod rooms;
pub(crate) mod settings;
mod setup;
pub(crate) use setup::invite;
mod stats;
mod sticky;
mod temproles;
mod tickets;
pub(crate) mod tools;
mod translate;
mod welcome;

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    future::Future,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

use futures::{future::BoxFuture, FutureExt};
use serde::Deserialize;
use serde_json::{json, Value};
use serenity::{
    all::{
        ApplicationFlags, AuditLogEntry, ChannelId, ClientBuilder, CommandInteraction,
        CommandOptionType, ComponentInteraction, ConnectionStage, Context, CreateAllowedMentions,
        CreateCommand, CreateCommandOption, CreateInteractionResponse,
        CreateInteractionResponseMessage, EditInteractionResponse, EventHandler, GatewayError,
        GatewayIntents, Guild, GuildChannel, GuildId, GuildMemberUpdateEvent, HttpBuilder,
        HttpError, Interaction, InviteCreateEvent, InviteDeleteEvent, Member, Message, MessageId,
        MessageUpdateEvent, ModalInteraction, PartialGuild, PartialGuildChannel, Reaction, Ready,
        ResolvedOption, ResolvedValue, ResumedEvent, RoleId, ShardId, ShardManager,
        ShardStageUpdateEvent, UnavailableGuild, User, UserId, VoiceState,
    },
    async_trait,
};
use songbird::SerenityInit;
use tokio::{runtime::Runtime, task::JoinSet};

use crate::{
    journal::{self, Here, Level},
    manager::{lock, Bot, Connector, Exit, Session, Status},
};
use privacy::Personal;

/// Zustand der Module eines Bots.
#[derive(Default)]
pub struct Store {
    giveaways: giveaway::Giveaways,
    roles: reaction::ReactionRoles,
    music: music::Players,
    welcome: welcome::Welcomes,
    logs: logs::Data,
    protection: protection::Data,
    cases: cases::Data,
    tickets: tickets::Data,
    custom: custom::Data,
    panels: panels::Data,
    backups: backup::Data,
    levels: levels::Data,
    community: community::Data,
    stats: stats::Data,
    events: events::Data,
    rooms: rooms::Data,
    economy: economy::Data,
    games: games::Data,
    cards: cards::Data,
    feeds: feeds::Data,
    ai: ai::Data,
    applications: applications::Data,
    modmail: modmail::Data,
    sticky: sticky::Data,
    language: language::Data,
    privacy: privacy::Data,
    adventure: adventure::Data,
    pets: pets::Data,
    fishing: fishing::Data,
    channels: channels::Data,
    temproles: temproles::Data,
    daily: daily::Data,
    confess: confess::Data,
    bump: bump::Data,
    shelves: music::shelves::Data,
    /// Steht schon vollstaendig in der Datenbank, es fehlen hoechstens Aenderungen.
    saved: AtomicBool,
    // Fluechtiges, das nicht gespeichert wird.
    watch: protection::Watch,
    cooldowns: levels::Cooldowns,
    invites: stats::Invites,
    speakers: rooms::Speakers,
    recordings: recording::Recordings,
    tables: economy::Tables,
    rounds: games::Rounds,
    trades: cards::Trades,
    chats: ai::Chats,
    desk: modmail::Desk,
    asked: privacy::Asked,
    pauses: custom::Pauses,
    sweeps: channels::Sweeps,
    pace: confess::Pace,
    /// Verbindung zu Discord, solange der Bot läuft.
    live: Mutex<Option<Context>>,
}

/// Derselbe Zustand zum Laden. Fehlende Teile eines aelteren Stands sind leer.
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct StoreData {
    giveaways: Vec<(MessageId, giveaway::Giveaway)>,
    roles: Vec<reaction::Saved>,
    music: Vec<(GuildId, music::Saved)>,
    welcome: Vec<(GuildId, welcome::Welcome)>,
    logs: Vec<(GuildId, logs::Logs)>,
    protection: Vec<(GuildId, protection::Protection)>,
    cases: Vec<(GuildId, cases::Cases)>,
    tickets: Vec<(GuildId, tickets::Tickets)>,
    custom: Vec<(GuildId, custom::Custom)>,
    panels: Vec<(GuildId, HashMap<MessageId, panels::Panel>)>,
    backups: Vec<(GuildId, Vec<backup::Backup>)>,
    levels: Vec<(GuildId, levels::Levels)>,
    community: Vec<(GuildId, community::Community)>,
    stats: Vec<(GuildId, stats::Stats)>,
    events: Vec<(GuildId, BTreeMap<MessageId, events::Meeting>)>,
    rooms: Vec<(GuildId, rooms::Rooms)>,
    economy: Vec<(GuildId, economy::Economy)>,
    games: Vec<(GuildId, games::Games)>,
    cards: Vec<(GuildId, cards::Cards)>,
    feeds: Vec<(GuildId, feeds::Feeds)>,
    ai: Vec<(GuildId, ai::Ai)>,
    applications: Vec<(GuildId, applications::Applications)>,
    modmail: Vec<(GuildId, modmail::Modmail)>,
    sticky: Vec<(GuildId, sticky::Stickies)>,
    language: Vec<(GuildId, language::Language)>,
    privacy: Vec<(GuildId, privacy::Privacy)>,
    adventure: Vec<(GuildId, adventure::Adventure)>,
    pets: Vec<(GuildId, pets::Pets)>,
    fishing: Vec<(GuildId, fishing::Fishing)>,
    channels: Vec<(GuildId, channels::Channels)>,
    temproles: Vec<(GuildId, temproles::TempRoles)>,
    daily: Vec<(GuildId, daily::Daily)>,
    confess: Vec<(GuildId, confess::Confess)>,
    bump: Vec<(GuildId, bump::Bump)>,
    shelves: Vec<(GuildId, music::shelves::Shelves)>,
}

/// Ein Modul auf einem Server als JSON. Gewinnspiele und Reaktionsrollen haben keinen
/// eigenen Server und stehen unter 0.
pub struct Part {
    pub module: &'static str,
    pub guild: u64,
    pub value: Value,
}

/// Was seit dem letzten Speichern womoeglich anders ist.
pub struct Changes {
    /// `parts` ist der ganze Stand, alles andere gibt es nicht mehr.
    pub all: bool,
    pub parts: Vec<Part>,
}

impl StoreData {
    pub fn from_parts(parts: BTreeMap<(String, u64), Value>) -> serde_json::Result<Self> {
        let mut all = serde_json::Map::new();
        for ((module, guild), mut value) in parts {
            if module == "roles" {
                all.insert(module, value);
            } else if module == "giveaways" {
                let entries = value.get_mut("all").map(Value::take);
                let entries = entries.as_ref().and_then(Value::as_object).cloned();
                all.insert(
                    module,
                    entries.into_iter().flatten().map(|e| json!(e)).collect(),
                );
            } else if let Some(list) = all.entry(module).or_insert(json!([])).as_array_mut() {
                list.push(json!([guild.to_string(), value]));
            }
        }
        serde_json::from_value(all.into())
    }
}

impl Store {
    fn set_live(&self, ctx: Option<Context>) {
        *lock(&self.live) = ctx;
    }

    fn live(&self) -> Option<Context> {
        lock(&self.live).clone()
    }

    /// Mitglieder aller Server zusammen, solange der Bot verbunden ist.
    pub(crate) fn members(&self) -> Option<u64> {
        let cache = self.live()?.cache;
        let count = |id| cache.guild(id).map_or(0, |g| g.member_count);
        Some(cache.guilds().into_iter().map(count).sum())
    }

    /// Titel, der gerade laeuft.
    pub(crate) fn song(&self) -> Option<String> {
        self.music.playing()
    }

    /// Aenderungen seit dem letzten Aufruf. Konnten sie nicht gespeichert werden, muss
    /// `save_again` folgen, sonst fehlen sie beim naechsten Mal.
    pub fn changes(&self) -> serde_json::Result<Changes> {
        let all = !self.saved.swap(true, Ordering::Relaxed);
        let mut parts = vec![];
        let result = self.collect(all, &mut parts);
        if result.is_err() {
            self.save_again();
        }
        result.map(|()| Changes { all, parts })
    }

    /// Das naechste Mal alles mit der Datenbank vergleichen.
    pub fn save_again(&self) {
        self.saved.store(false, Ordering::Relaxed);
    }

    fn collect(&self, all: bool, parts: &mut Vec<Part>) -> serde_json::Result<()> {
        let mut add = |module, guild, value| {
            parts.push(Part {
                module,
                guild,
                value,
            })
        };
        let giveaways: HashMap<_, _> = self.giveaways.save().into_iter().collect();
        add(
            "giveaways",
            0,
            json!({"all": serde_json::to_value(giveaways)?}),
        );
        add("roles", 0, serde_json::to_value(self.roles.save())?);
        for (guild, own) in self.music.save() {
            add("music", guild.get(), serde_json::to_value(own)?);
        }
        for (guild, own) in self.welcome.save() {
            add("welcome", guild.get(), serde_json::to_value(own)?);
        }
        macro_rules! guilds {
            ($($module:ident)*) => {$(
                for (guild, own) in self.$module.changed(all) {
                    add(stringify!($module), guild.get(), serde_json::to_value(own)?);
                }
            )*};
        }
        guilds!(logs protection cases tickets custom panels backups levels community stats
            events rooms economy games cards feeds ai applications modmail sticky language privacy
            adventure pets fishing channels temproles daily confess bump shelves);
        Ok(())
    }

    /// Was über ein Mitglied gespeichert ist, in der Sprache des Servers.
    pub fn about_member(&self, guild: GuildId, user: UserId) -> Vec<String> {
        within(self, guild, || {
            let mut all = vec![];
            macro_rules! modules {
                ($($module:ident)*) => {$(
                    all.extend(self.$module.read(guild, |own| own.about(user)));
                )*};
            }
            modules!(levels economy cards games adventure pets fishing community events stats applications
                confess bump shelves);
            all.extend(self.giveaways.about(guild, user));
            all.extend(self.music.about(guild, user));
            modules!(cases tickets modmail privacy temproles);
            all
        })
    }

    /// `all`: auch, was der Server trotz Löschwunsch behalten darf.
    pub fn forget_member(&self, guild: GuildId, user: UserId, all: bool) {
        macro_rules! modules {
            ($($module:ident)*) => {$(
                self.$module.with(guild, |own| own.forget(user, all));
            )*};
        }
        modules!(levels economy cards games community events stats applications cases tickets
            modmail privacy adventure pets fishing temproles confess bump shelves);
        self.giveaways.forget(guild, user);
        self.music.forget(guild, user);
        self.chats.forget(user);
        self.pauses.forget(user);
        self.pace.forget(user);
    }

    /// Alle Mitglieder eines Servers, über die etwas gespeichert ist.
    fn people(&self, guild: GuildId) -> BTreeSet<UserId> {
        let mut all = BTreeSet::new();
        macro_rules! modules {
            ($($module:ident)*) => {$(
                all.extend(self.$module.read(guild, |own| own.people()));
            )*};
        }
        modules!(levels economy cards games community events stats applications cases tickets
            modmail privacy adventure pets fishing temproles confess bump shelves);
        all.extend(self.giveaways.people(guild));
        all.extend(self.music.people(guild));
        all
    }

    /// Alle Server mit gespeicherten Daten.
    fn guilds(&self) -> BTreeSet<GuildId> {
        let mut all = BTreeSet::new();
        macro_rules! modules {
            ($($module:ident)*) => {$( all.extend(self.$module.ids()); )*};
        }
        modules!(logs protection cases tickets custom panels backups levels community stats
            events rooms economy games cards feeds ai applications modmail sticky language
            privacy adventure pets fishing channels temproles daily confess bump shelves);
        all.extend(self.giveaways.guilds());
        all.extend(self.roles.guilds());
        all.extend(self.music.guilds());
        all.extend(self.welcome.guilds());
        all
    }

    /// Löscht alles zu einem Server, auch die Einstellungen.
    fn forget_guild(&self, guild: GuildId) {
        macro_rules! modules {
            ($($module:ident)*) => {$( self.$module.remove(guild); )*};
        }
        modules!(logs protection cases tickets custom panels backups levels community stats
            events rooms economy games cards feeds ai applications modmail sticky language
            privacy adventure pets fishing channels temproles daily confess bump shelves);
        self.giveaways.forget_guild(guild);
        self.roles.forget_guild(guild);
        self.music.forget_guild(guild);
        self.welcome.forget_guild(guild);
        self.save_again();
    }

    pub fn load(data: StoreData) -> Self {
        Self {
            giveaways: giveaway::Giveaways::load(data.giveaways),
            roles: reaction::ReactionRoles::load(data.roles),
            music: music::Players::load(data.music),
            welcome: welcome::Welcomes::load(data.welcome),
            logs: kit::Guilds::load(data.logs),
            protection: kit::Guilds::load(data.protection),
            cases: kit::Guilds::load(data.cases),
            tickets: kit::Guilds::load(data.tickets),
            custom: kit::Guilds::load(data.custom),
            panels: kit::Guilds::load(data.panels),
            backups: kit::Guilds::load(data.backups),
            levels: kit::Guilds::load(data.levels),
            community: kit::Guilds::load(data.community),
            stats: kit::Guilds::load(data.stats),
            events: kit::Guilds::load(data.events),
            rooms: kit::Guilds::load(data.rooms),
            economy: kit::Guilds::load(data.economy),
            games: kit::Guilds::load(data.games),
            cards: kit::Guilds::load(data.cards),
            feeds: kit::Guilds::load(data.feeds),
            ai: kit::Guilds::load(data.ai),
            applications: kit::Guilds::load(data.applications),
            modmail: kit::Guilds::load(data.modmail),
            sticky: kit::Guilds::load(data.sticky),
            language: kit::Guilds::load(data.language),
            privacy: kit::Guilds::load(data.privacy),
            adventure: kit::Guilds::load(data.adventure),
            pets: kit::Guilds::load(data.pets),
            fishing: kit::Guilds::load(data.fishing),
            channels: kit::Guilds::load(data.channels),
            temproles: kit::Guilds::load(data.temproles),
            daily: kit::Guilds::load(data.daily),
            confess: kit::Guilds::load(data.confess),
            bump: kit::Guilds::load(data.bump),
            shelves: kit::Guilds::load(data.shelves),
            ..Self::default()
        }
    }
}

#[derive(Default)]
pub struct DiscordConnector {
    /// Andere Adresse statt der von Discord, nur fuer Tests.
    pub api: Option<String>,
}

impl Connector for DiscordConnector {
    fn http(&self, token: &crate::secret::Secret) -> serenity::all::Http {
        let http = HttpBuilder::new(token.expose());
        match &self.api {
            Some(api) => http.proxy(api).ratelimiter_disabled(true).build(),
            None => http.build(),
        }
    }

    fn run(&self, session: Session) -> BoxFuture<'static, Exit> {
        let own = Self {
            api: self.api.clone(),
        };
        async move {
            let runtime = match BotRuntime::new() {
                Ok(r) => r,
                Err(_) => return Exit::Fatal("Zu wenig Systemressourcen für den Bot.".into()),
            };
            match runtime.0.as_ref().map(|r| r.spawn(connect(session, own))) {
                Some(task) => task
                    .await
                    .unwrap_or_else(|_| Exit::Fatal("Interner Fehler im Bot.".into())),
                None => Exit::Fatal("Interner Fehler im Bot.".into()),
            }
        }
        .boxed()
    }
}

/// Eigene Runtime je Lauf. serenity laesst sonst Hintergrundtasks zurueck: Wird ein
/// Bot waehrend des Verbindens gestoppt, wuerde dessen Shard-Warteschlange weiter
/// versuchen, ihn online zu bringen. Mit der Runtime endet garantiert alles.
struct BotRuntime(Option<Runtime>);

impl BotRuntime {
    fn new() -> std::io::Result<Self> {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("discord-bot")
            .enable_all()
            .build()
            .map(|r| Self(Some(r)))
    }
}

impl Drop for BotRuntime {
    fn drop(&mut self) {
        if let Some(r) = self.0.take() {
            // Ein normaler Drop wuerde blockieren und im async-Kontext abstuerzen.
            r.shutdown_background();
        }
    }
}

/// Fehlertext ohne URLs und Rohdaten; Interaktions-URLs enthalten Tokens.
fn describe(e: &serenity::Error) -> String {
    match e {
        serenity::Error::Http(HttpError::UnsuccessfulRequest(r)) => say!(
            "Discord antwortet mit {} (Code {}): {}" | "Discord answers with {} (code {}): {}",
            r.status_code.as_u16(),
            r.error.code,
            r.error.message
        ),
        serenity::Error::Http(_) => tr("Discord ist nicht erreichbar.").into(),
        serenity::Error::Gateway(g) => format!("Gateway-Fehler: {g}"),
        _ => "Verbindung zu Discord unterbrochen.".into(),
    }
}

/// Fuer das Protokoll im Dashboard.
pub(crate) fn describe_german(e: &serenity::Error) -> String {
    language::in_german(|| describe(e))
}

fn classify(e: &serenity::Error) -> Exit {
    match e {
        serenity::Error::Http(h) if h.status_code().is_some_and(|s| s.as_u16() == 401) => {
            Exit::Fatal("Discord lehnt das Token ab.".into())
        }
        serenity::Error::Gateway(
            GatewayError::InvalidAuthentication | GatewayError::NoAuthentication,
        ) => Exit::Fatal("Discord lehnt das Token ab.".into()),
        serenity::Error::Gateway(
            GatewayError::DisallowedGatewayIntents | GatewayError::InvalidGatewayIntents,
        ) => Exit::Fatal("Discord lehnt die angeforderten Intents ab.".into()),
        serenity::Error::Gateway(
            GatewayError::OverloadedShard | GatewayError::InvalidShardData,
        ) => Exit::Fatal("Der Bot ist auf zu vielen Servern für einen einzelnen Shard.".into()),
        other => Exit::Retry(describe(other)),
    }
}

/// Module, die ohne den „Server Members Intent“ nichts von neuen Mitgliedern erfahren.
const NEED_MEMBERS: [&str; 5] = ["welcome", "protection", "logs", "stats", "temproles"];
/// Module, die Nachrichteninhalte lesen muessen.
const NEED_CONTENT: [&str; 8] = [
    "custom", "logs", "voice", "games", "ai", "modmail", "channels", "bump",
];

fn any(bot: &Bot, modules: &[&str]) -> bool {
    modules.iter().any(|m| bot.has(m))
}

/// Im Developer Portal freigeschaltete Intents. Ohne Freigabe wuerde Discord die ganze
/// Verbindung ablehnen.
#[derive(Clone, Copy, Default)]
struct Granted {
    members: bool,
    content: bool,
}

impl Granted {
    fn new(flags: ApplicationFlags) -> Self {
        use ApplicationFlags as F;
        let members = F::GATEWAY_GUILD_MEMBERS | F::GATEWAY_GUILD_MEMBERS_LIMITED;
        let content = F::GATEWAY_MESSAGE_CONTENT | F::GATEWAY_MESSAGE_CONTENT_LIMITED;
        Self {
            members: flags.intersects(members),
            content: flags.intersects(content),
        }
    }

    /// Hinweis auf Module, denen eine Freigabe fehlt.
    fn warning(self, bot: &Bot) -> Option<String> {
        let members = !self.members && any(bot, &NEED_MEMBERS);
        let content = !self.content && any(bot, &NEED_CONTENT);
        let names = match (members, content) {
            (true, true) => "„Server Members Intent“ und „Message Content Intent“",
            (true, false) => "„Server Members Intent“",
            (false, true) => "„Message Content Intent“",
            _ => return None,
        };
        Some(format!("Einige Module sind noch eingeschränkt: Schalte im Discord Developer Portal unter „Bot“ {names} ein und starte den Bot neu."))
    }
}

fn intents(bot: &Bot, granted: Granted) -> GatewayIntents {
    use GatewayIntents as I;
    let mut i = I::GUILDS;
    let wanted: [(&[&str], I); 7] = [
        (&["modmail"], I::DIRECT_MESSAGES),
        (
            &["music", "logs", "levels", "stats", "voice", "custom"],
            I::GUILD_VOICE_STATES,
        ),
        (&["reaction", "community"], I::GUILD_MESSAGE_REACTIONS),
        (
            &[
                "logs",
                "levels",
                "stats",
                "community",
                "custom",
                "voice",
                "games",
                "ai",
                "modmail",
                "channels",
                "bump",
            ],
            I::GUILD_MESSAGES,
        ),
        (&["logs"], I::GUILD_MODERATION),
        (&["stats"], I::GUILD_INVITES),
        (
            &NEED_MEMBERS,
            if granted.members {
                I::GUILD_MEMBERS
            } else {
                I::empty()
            },
        ),
    ];
    for (modules, intent) in wanted {
        if any(bot, modules) {
            i |= intent;
        }
    }
    // Nur Abläufe zu Beitritten und Rollen brauchen das, der Rest des Moduls läuft auch so.
    if granted.members && bot.has("custom") {
        i |= I::GUILD_MEMBERS;
    }
    if granted.content && any(bot, &NEED_CONTENT) {
        i |= I::MESSAGE_CONTENT;
    }
    i
}

async fn connect(session: Session, own: DiscordConnector) -> Exit {
    let stopped = || Exit::Retry("Gestoppt.".into());
    let bot = session.bot.clone();

    // Erst per REST pruefen: liefert bei falschem Token sofort einen klaren Fehler.
    let Some(token) = bot.token() else {
        return Exit::Fatal("Für diesen Bot ist kein Token hinterlegt.".into());
    };
    let new_http = || own.http(&token);
    let http = new_http();
    let me = tokio::select! {
        _ = session.cancelled() => return stopped(),
        r = tokio::time::timeout(Duration::from_secs(30), http.get_current_user()) => match r {
            Ok(Ok(me)) => me,
            Ok(Err(e)) => return classify(&e),
            Err(_) => return Exit::Retry("Zeitüberschreitung bei Discord.".into()),
        },
    };
    session.identify(me.id.get());
    session.update(|l| {
        l.username = Some(me.tag());
        l.avatar = me.avatar_url();
    });

    let mut granted = Granted::default();
    if any(&bot, &NEED_MEMBERS) || any(&bot, &NEED_CONTENT) {
        let info = http.get_current_application_info();
        let info = tokio::time::timeout(Duration::from_secs(15), info).await;
        let flags = info.ok().and_then(Result::ok).and_then(|i| i.flags);
        granted = flags.map_or(granted, Granted::new);
    }

    // Ab 2.500 Servern verlangt Discord mehrere Verbindungen und sagt, wie viele.
    let gateway = tokio::time::timeout(Duration::from_secs(15), http.get_bot_gateway()).await;
    let shards = match gateway {
        Ok(Ok(gateway)) if gateway.session_start_limit.remaining < gateway.shards.into() => {
            let hours = gateway.session_start_limit.reset_after.div_ceil(3_600_000);
            return Exit::Retry(format!(
                "Discord lässt heute keine neuen Verbindungen mehr zu, wieder in etwa {hours} Std."
            ));
        }
        Ok(Ok(gateway)) => gateway.shards.max(1),
        Ok(Err(e)) => return classify(&e),
        Err(_) => return Exit::Retry("Zeitüberschreitung bei Discord.".into()),
    };

    let mut cache = serenity::cache::Settings::default();
    // Fuer das Protokoll geloeschter und bearbeiteter Nachrichten, je Kanal.
    cache.max_messages = if bot.has("logs") { 200 } else { 0 };
    let intents = intents(&bot, granted);
    let renew = Arc::new(AtomicBool::new(true));
    let mut builder = ClientBuilder::new_with_http(new_http(), intents)
        .status(bot.presence().status())
        .cache_settings(cache)
        .event_handler(Handler {
            session: session.clone(),
            warning: granted.warning(&bot),
            ticking: AtomicBool::new(false),
            renew: renew.clone(),
            shards,
            up: Mutex::default(),
        });
    let voice = any(&bot, &["music", "voice"]).then(songbird::Songbird::serenity);
    if let Some(voice) = &voice {
        builder = builder.register_songbird_with(voice.clone());
    }
    let mut client = match builder.await {
        Ok(c) => c,
        Err(e) => return classify(&e),
    };

    let count = shards;
    let shards = client.shard_manager.clone();
    // Wird beim Verlassen der Funktion abgebrochen.
    let mut helpers = JoinSet::new();
    helpers.spawn(watch_shards(shards.clone(), count, session.clone()));
    helpers.spawn(presence::run(
        shards.clone(),
        client.cache.clone(),
        bot.clone(),
        renew,
    ));
    if bot.has("giveaway") {
        let ticker = giveaway::ticker(client.http.clone(), session.clone());
        helpers.spawn(journal::within(Some(Here::new(&bot)), ticker));
    }

    let cache = client.cache.clone();
    let result = {
        tokio::select! {
            r = client.start_shards(count) => Some(r),
            _ = session.cancelled() => {
                if let Some(voice) = &voice {
                    bot.store().music.close();
                    let active = cache.guilds().into_iter().filter(|g| voice.get(*g).is_some());
                    let leave = futures::future::join_all(active.map(|g| voice.remove(g)));
                    let _ = tokio::time::timeout(Duration::from_secs(3), leave).await;
                }
                let _ = tokio::time::timeout(Duration::from_secs(8), shards.shutdown_all()).await;
                None
            }
        }
    };
    bot.store().music.set_live(None);
    bot.store().set_live(None);
    match result {
        None => stopped(),
        Some(Ok(())) => Exit::Retry("Verbindung zu Discord unterbrochen.".into()),
        Some(Err(e)) => classify(&e),
    }
}

/// serenity verbindet abgebrochene Shards selbst neu, meldet Fehlversuche aber nicht.
/// Ohne diesen Abgleich bliebe der Status bei einem Netzausfall auf "online".
///
/// Als verbunden gilt ein Bot erst, wenn alle Verbindungen stehen. Discord laesst nur
/// alle fuenf Sekunden eine neue zu.
async fn watch_shards(shards: Arc<ShardManager>, count: u32, session: Session) {
    let began = Instant::now();
    let patience = Duration::from_secs(60 + 6 * u64::from(count - 1));
    loop {
        tokio::time::sleep(Duration::from_secs(5)).await;
        let runners = shards.runners.lock().await;
        let up = runners
            .values()
            .filter(|r| r.stage == ConnectionStage::Connected)
            .count() as u32;
        let latency = runners.values().filter_map(|r| r.latency).max();
        drop(runners);
        let connected = up >= count;
        session.update(|l| l.latency = latency.map(|t| t.as_millis() as u64));
        session.update(|l| match l.status {
            Status::Reconnecting if connected => {
                l.status = Status::Online;
                l.error = None;
            }
            Status::Online if !connected => l.status = Status::Reconnecting,
            Status::Starting if !connected && began.elapsed() > patience => {
                l.status = Status::Reconnecting;
                l.error = Some("Das Discord-Gateway ist nicht erreichbar.".into());
            }
            Status::Reconnecting if up > 0 => {
                l.error = Some(format!("{up} von {count} Verbindungen zu Discord stehen."));
            }
            _ => {}
        });
    }
}

struct Handler {
    session: Session,
    /// Hinweis, der auch bei bestehender Verbindung sichtbar bleibt.
    warning: Option<String>,
    /// Die Uhr laeuft schon; `ready` kommt nach jeder neuen Sitzung wieder.
    ticking: AtomicBool,
    /// Status und Aktivität neu senden.
    renew: Arc<AtomicBool>,
    /// So viele Verbindungen hat der Bot insgesamt.
    shards: u32,
    /// Die davon, die gerade stehen.
    up: Mutex<HashSet<ShardId>>,
}

impl Handler {
    fn online(&self, shard: ShardId) {
        let mut up = lock(&self.up);
        up.insert(shard);
        if up.len() < self.shards as usize {
            return;
        }
        self.session.update(|l| {
            l.status = Status::Online;
            l.error = self.warning.clone();
        });
    }

    /// Verarbeitet ein Ereignis in der Sprache des Servers. Was dabei schiefgeht, steht
    /// im Protokoll des Bots.
    async fn speak(&self, what: &str, guild: Option<GuildId>, task: impl Future<Output = ()>) {
        let bot = &self.session.bot;
        let began = Instant::now();
        let timed = async {
            task.await;
            if journal::is_detailed() {
                journal::detail("", &format!("Ereignis: {what}"), began.elapsed());
            }
        };
        let store = bot.store();
        journal::within(Some(Here::new(bot)), speak(&store, guild, timed)).await;
    }
}

/// Name einer Eingabe fuer das Protokoll und ihr Modul. Angaben des Mitglieds fehlen.
fn label(interaction: &Interaction) -> (String, &'static str) {
    use serenity::all::CommandDataOptionValue::{SubCommand, SubCommandGroup};
    let short = |id: &str| id.split(':').next().unwrap_or_default().to_owned();
    match interaction {
        Interaction::Command(cmd) | Interaction::Autocomplete(cmd) => {
            let mut name = format!("/{}", cmd.data.name);
            let mut options = &cmd.data.options;
            let mut first = cmd.data.name.as_str();
            while let Some((sub, inner)) = options.first().and_then(|o| match &o.value {
                SubCommand(inner) | SubCommandGroup(inner) => Some((&o.name, inner)),
                _ => None,
            }) {
                name = format!("{name} {sub}");
                if first == "manage" {
                    first = sub;
                }
                options = inner;
            }
            let own = cmd.data.guild_id.map(|_| "custom");
            (name, own.or(module_of(first)).unwrap_or_default())
        }
        Interaction::Component(c) => {
            let id = short(&c.data.custom_id);
            (format!("Schaltfläche {id}"), part_of(&id))
        }
        Interaction::Modal(m) => {
            let id = short(&m.data.custom_id);
            (format!("Formular {id}"), part_of(&id))
        }
        _ => ("Eingabe".into(), ""),
    }
}

/// Modul einer Schaltfläche nach dem Anfang ihrer Kennung.
fn part_of(id: &str) -> &'static str {
    match id {
        "tone" => "music",
        "verify" => "protection",
        "ticket" => "tickets",
        "apply" => "applications",
        "modmail" => "modmail",
        "roles" => "reaction",
        "backup" => "backup",
        "idea" => "community",
        "event" => "events",
        "record" => "voice",
        "blackjack" => "economy",
        "game" => "games",
        "cards" => "cards",
        "adventure" => "adventure",
        "pets" => "pets",
        "fishing" => "fishing",
        "embed" => "custom",
        "confess" => "confess",
        _ if id == giveaway::BUTTON => "giveaway",
        _ => "",
    }
}

#[async_trait]
impl EventHandler for Handler {
    async fn ready(&self, ctx: Context, ready: Ready) {
        self.session.update(|l| {
            l.username = Some(ready.user.tag());
            l.application_id = Some(ready.application.id.to_string());
            // serenity fuehrt Ereignisse nebenlaeufig aus. Der Cache kennt auch Server,
            // deren `guild_create` dieses `ready` schon ueberholt hat.
            let guilds = ready.guilds.iter().map(|g| {
                let name = ctx.cache.guild(g.id).map(|g| g.name.clone());
                (g.id.get(), name)
            });
            l.guilds_ready((ctx.shard_id.0, self.shards), guilds);
        });
        self.online(ctx.shard_id);
        ctx.http.set_application_id(ready.application.id);
        self.renew.store(true, Ordering::Relaxed);
        // Das Folgende gilt fuer den ganzen Bot, nicht je Verbindung.
        if ctx.shard_id.0 != 0 {
            return;
        }
        self.session.bot.store().set_live(Some(ctx.clone()));
        if self.session.bot.has("music") {
            self.session.bot.store().music.set_live(Some(ctx.clone()));
        }
        if let Err(e) = ctx
            .http
            .create_global_commands(&localized(&commands(&self.session.bot)))
            .await
        {
            let message = format!("Slash-Befehle nicht registriert: {}", describe(&e));
            tracing::warn!(bot = %self.session.bot.id, "{message}");
            self.session.update(|l| l.error = Some(message));
        }
        if !self.ticking.swap(true, Ordering::Relaxed) {
            if self.session.bot.has("feeds") {
                let feeds = feeds::run(ctx.clone(), self.session.bot.clone());
                let here = Here::new(&self.session.bot);
                tokio::spawn(journal::within(Some(here), feeds));
            }
            let here = Here::new(&self.session.bot);
            let clock = clock(ctx, self.session.bot.clone());
            tokio::spawn(journal::within(Some(here), clock));
        }
    }

    async fn resume(&self, ctx: Context, _: ResumedEvent) {
        self.online(ctx.shard_id);
    }

    async fn shard_stage_update(&self, _: Context, event: ShardStageUpdateEvent) {
        if event.new != ConnectionStage::Connected {
            lock(&self.up).remove(&event.shard_id);
        }
        self.session.update(|l| {
            // Beim ersten Verbindungsaufbau bleibt es bei "starting". "online"
            // setzen nur `ready` und `resume`.
            if event.new != ConnectionStage::Connected && l.status == Status::Online {
                l.status = Status::Reconnecting;
            }
        });
    }

    async fn guild_create(&self, ctx: Context, guild: Guild, _: Option<bool>) {
        let id = guild.id;
        self.session
            .update(|l| l.guild_available(id.get(), guild.name));
        // `guild_create` kann `ready` ueberholen, erst danach steht die Anwendungs-ID fest.
        for _ in 0..50 {
            if ctx.http.application_id().is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        let user = ctx.cache.current_user().id;
        let bot = &self.session.bot;
        let custom = custom::registered(bot, id);
        let here = Here::new(bot).on(Some(id));
        let sync = music::sounds::sync(&ctx.http, user, id, bot.has("music"), custom);
        journal::within(Some(here), sync).await;
        if bot.has("stats") {
            stats::remember(&ctx, bot, id).await;
        }
    }

    async fn guild_member_addition(&self, ctx: Context, member: Member) {
        let guild = Some(member.guild_id);
        let task = async {
            let bot = &self.session.bot;
            privacy::on_return(bot, member.guild_id, member.user.id);
            if bot.has("stats") {
                stats::on_join(&ctx, bot, &member).await;
            }
            if bot.has("logs") {
                logs::joined(&ctx, bot, &member).await;
            }
            // Wer beim Beitritt gekickt wird, braucht keine Begruessung.
            if bot.has("protection") && !protection::on_join(&ctx, bot, &member).await {
                return;
            }
            if bot.has("welcome") {
                welcome::on_join(&ctx, bot, &member).await;
            }
            if bot.has("temproles") {
                temproles::on_join(&ctx, bot, &member).await;
            }
            if bot.has("custom") {
                custom::flows::on_join(&ctx, bot, &member).await;
            }
        };
        self.speak("Beitritt", guild, task).await;
    }

    async fn guild_member_removal(
        &self,
        ctx: Context,
        guild: GuildId,
        user: User,
        _: Option<Member>,
    ) {
        let task = async {
            let bot = &self.session.bot;
            if bot.has("stats") {
                stats::on_leave(bot, guild, user.id);
            }
            if bot.has("logs") {
                logs::left(&ctx, bot, guild, &user).await;
            }
            if bot.has("welcome") {
                welcome::on_leave(&ctx, bot, guild, &user).await;
            }
            if bot.has("custom") {
                custom::flows::on_leave(&ctx, bot, guild, &user).await;
            }
            privacy::on_leave(bot, guild, user.id);
        };
        self.speak("Austritt", Some(guild), task).await;
    }

    async fn guild_member_update(
        &self,
        ctx: Context,
        old: Option<Member>,
        new: Option<Member>,
        _: GuildMemberUpdateEvent,
    ) {
        let bot = &self.session.bot;
        let Some(new) = new.filter(|_| bot.has("custom")) else {
            return;
        };
        let task = custom::flows::on_roles(&ctx, bot, old.as_ref(), &new);
        self.speak("Mitglied geändert", Some(new.guild_id), task)
            .await;
    }

    async fn message(&self, ctx: Context, m: Message) {
        let guild = m.guild_id;
        let task = async {
            let bot = &self.session.bot;
            if let Some(guild) = m.guild_id {
                if bot.has("channels") {
                    channels::on_message(&ctx, bot, guild, &m).await;
                }
                if bot.has("bump") {
                    bump::on_message(&ctx, bot, guild, &m).await;
                }
            }
            if m.author.bot || m.webhook_id.is_some() {
                return;
            }
            let Some(guild) = m.guild_id else {
                if bot.has("modmail") {
                    modmail::on_direct(&ctx, bot, &m).await;
                }
                return;
            };
            if bot.has("stats") {
                stats::on_message(bot, guild);
            }
            if bot.has("levels") {
                levels::on_message(&ctx, bot, guild, &m).await;
            }
            if bot.has("community") {
                community::on_message(&ctx, bot, guild, &m).await;
            }
            if bot.has("custom") {
                sticky::on_message(bot, guild, m.channel_id);
                custom::on_message(&ctx, bot, guild, &m).await;
                custom::flows::on_message(&ctx, bot, guild, &m).await;
            }
            if bot.has("modmail") {
                modmail::on_message(&ctx, bot, guild, &m).await;
            }
            if bot.has("voice") {
                rooms::on_message(&ctx, bot, guild, &m).await;
            }
            if bot.has("games") {
                games::on_message(&ctx, bot, guild, &m).await;
            }
            if bot.has("ai") {
                ai::on_message(&ctx, bot, guild, &m).await;
            }
        };
        self.speak("Nachricht", guild, task).await;
    }

    async fn message_delete(
        &self,
        ctx: Context,
        channel: ChannelId,
        id: MessageId,
        guild: Option<GuildId>,
    ) {
        let task = async {
            if let Some(guild) = guild.filter(|_| self.session.bot.has("logs")) {
                logs::deleted(&ctx, &self.session.bot, guild, channel, &[id]).await;
            }
        };
        self.speak("gelöschte Nachricht", guild, task).await;
    }

    async fn message_delete_bulk(
        &self,
        ctx: Context,
        channel: ChannelId,
        ids: Vec<MessageId>,
        guild: Option<GuildId>,
    ) {
        let task = async {
            if let Some(guild) = guild.filter(|_| self.session.bot.has("logs")) {
                logs::deleted(&ctx, &self.session.bot, guild, channel, &ids).await;
            }
        };
        self.speak("gelöschte Nachrichten", guild, task).await;
    }

    async fn message_update(
        &self,
        ctx: Context,
        old: Option<Message>,
        new: Option<Message>,
        event: MessageUpdateEvent,
    ) {
        let guild = event.guild_id;
        let task = async {
            if self.session.bot.has("bump") {
                bump::on_update(&ctx, &self.session.bot, &event).await;
            }
            if let Some(new) = new.filter(|_| self.session.bot.has("logs")) {
                logs::edited(&ctx, &self.session.bot, old, &new).await;
            }
        };
        self.speak("bearbeitete Nachricht", guild, task).await;
    }

    async fn guild_audit_log_entry_create(&self, ctx: Context, e: AuditLogEntry, guild: GuildId) {
        let task = async {
            if self.session.bot.has("logs") {
                logs::audit(&ctx, &self.session.bot, guild, &e).await;
            }
        };
        self.speak("Audit-Log", Some(guild), task).await;
    }

    async fn channel_delete(&self, _: Context, channel: GuildChannel, _: Option<Vec<Message>>) {
        let bot = &self.session.bot;
        tickets::on_channel_delete(bot, channel.guild_id, channel.id);
        stats::on_channel_delete(bot, channel.guild_id, channel.id);
        rooms::on_channel_delete(bot, channel.guild_id, channel.id);
        sticky::on_channel_delete(bot, channel.guild_id, channel.id);
        channels::on_channel_delete(bot, channel.guild_id, channel.id);
        daily::on_channel_delete(bot, channel.guild_id, channel.id);
        confess::on_channel_delete(bot, channel.guild_id, channel.id);
        bump::on_channel_delete(bot, channel.guild_id, channel.id);
    }

    async fn thread_delete(&self, _: Context, t: PartialGuildChannel, _: Option<GuildChannel>) {
        modmail::on_channel_delete(&self.session.bot, t.guild_id, t.id);
    }

    async fn invite_create(&self, ctx: Context, data: InviteCreateEvent) {
        if let Some(guild) = data.guild_id.filter(|_| self.session.bot.has("stats")) {
            stats::remember(&ctx, &self.session.bot, guild).await;
        }
    }

    async fn invite_delete(&self, ctx: Context, data: InviteDeleteEvent) {
        if let Some(guild) = data.guild_id.filter(|_| self.session.bot.has("stats")) {
            stats::remember(&ctx, &self.session.bot, guild).await;
        }
    }

    async fn voice_state_update(&self, ctx: Context, old: Option<VoiceState>, new: VoiceState) {
        let guild = new.guild_id;
        let task = async {
            let bot = &self.session.bot;
            if bot.has("logs") {
                logs::voice(&ctx, bot, old.as_ref(), &new).await;
            }
            if bot.has("voice") {
                recording::on_voice(&ctx, bot, old.as_ref(), &new).await;
                rooms::on_voice(&ctx, bot, old.as_ref(), &new).await;
            }
            if bot.has("music") {
                music::on_voice(&ctx, bot, old.as_ref(), &new).await;
            }
            if bot.has("custom") {
                custom::flows::on_voice(&ctx, bot, old.as_ref(), &new).await;
            }
        };
        self.speak("Sprachkanal", guild, task).await;
    }

    async fn guild_update(&self, _: Context, _: Option<Guild>, guild: PartialGuild) {
        self.session
            .update(|l| l.guild_renamed(guild.id.get(), guild.name));
    }

    async fn guild_delete(&self, _: Context, guild: UnavailableGuild, _: Option<Guild>) {
        // `unavailable` heisst Discord-Stoerung, nicht Rauswurf.
        let id = guild.id.get();
        self.session.update(|l| match guild.unavailable {
            true => l.guild_unavailable(id),
            false => l.guild_removed(id),
        });
    }

    async fn reaction_add(&self, ctx: Context, r: Reaction) {
        let guild = r.guild_id;
        let task = async {
            if self.session.bot.has("reaction") {
                reaction::on_reaction(&ctx, &self.session.bot, &r, true).await;
            }
            if self.session.bot.has("community") {
                community::on_reaction(&ctx, &self.session.bot, &r).await;
            }
        };
        self.speak("Reaktion", guild, task).await;
    }

    async fn reaction_remove(&self, ctx: Context, r: Reaction) {
        if self.session.bot.has("reaction") {
            reaction::on_reaction(&ctx, &self.session.bot, &r, false).await;
        }
    }

    async fn interaction_create(&self, ctx: Context, interaction: Interaction) {
        let guild = guild_of(&interaction);
        let task = async {
            let bot = &self.session.bot;
            let began = Instant::now();
            let result = match &interaction {
                Interaction::Component(c) if c.data.custom_id.starts_with("menu:") => {
                    menu::button_pressed(&ctx, bot, c).await
                }
                Interaction::Modal(m) if m.data.custom_id == "menu:query" => {
                    menu::modal(&ctx, bot, m).await
                }
                Interaction::Command(cmd) => {
                    let inner = manage::unwrap(cmd);
                    dispatch(&ctx, bot, inner.as_ref().unwrap_or(cmd)).await
                }
                Interaction::Autocomplete(cmd) if bot.has("music") => {
                    let inner = manage::unwrap(cmd);
                    music::autocomplete(&ctx, bot, inner.as_ref().unwrap_or(cmd)).await
                }
                Interaction::Component(c) => component(&ctx, bot, c).await,
                Interaction::Modal(m) => modal(&ctx, bot, m).await,
                _ => Ok(()),
            };
            let (name, area) = label(&interaction);
            if let Interaction::Command(cmd) = &interaction {
                // Auf einem einzelnen Server gibt es nur Befehle mit selbst gewählten Namen.
                let name = cmd.data.guild_id.is_none().then_some(name.as_str());
                bot.usage.command(name, began.elapsed(), result.is_err());
            }
            match (result, &interaction) {
                (Err(e), _) => {
                    journal::note(Level::Warn, area, &journal::refused(&name, &e));
                }
                (_, Interaction::Command(_)) => journal::command(area, &name, began.elapsed()),
                (_, Interaction::Autocomplete(_)) => {}
                _ => journal::detail(area, &name, began.elapsed()),
            }
        };
        self.speak("Eingabe", guild, task).await;
    }
}

fn guild_of(interaction: &Interaction) -> Option<GuildId> {
    match interaction {
        Interaction::Command(c) | Interaction::Autocomplete(c) => c.guild_id,
        Interaction::Component(c) => c.guild_id,
        Interaction::Modal(m) => m.guild_id,
        _ => None,
    }
}

async fn component(ctx: &Context, bot: &Bot, c: &ComponentInteraction) -> serenity::Result<()> {
    let id = c.data.custom_id.as_str();
    match id.split(':').next().unwrap_or_default() {
        _ if id == giveaway::BUTTON => giveaway::on_button(ctx, bot, c).await,
        "setup" => setup::on_component(ctx, bot, c).await,
        "privacy" => privacy::on_button(ctx, bot, c).await,
        "tone" if bot.has("music") => match c.guild_id {
            Some(guild) => music::tone::on_button(ctx, bot, c, guild).await,
            None => Ok(()),
        },
        "verify" if bot.has("protection") => protection::on_button(ctx, bot, c).await,
        "ticket" if bot.has("tickets") => tickets::on_button(ctx, bot, c).await,
        "apply" if bot.has("applications") => applications::on_button(ctx, bot, c).await,
        "modmail" if bot.has("modmail") => modmail::on_button(ctx, bot, c).await,
        "roles" if bot.has("reaction") => panels::on_button(ctx, bot, c).await,
        "backup" if bot.has("backup") => backup::on_button(ctx, bot, c).await,
        "idea" if bot.has("community") => community::on_button(ctx, bot, c).await,
        "event" if bot.has("events") => events::on_button(ctx, bot, c).await,
        "record" if bot.has("voice") => recording::on_button(ctx, bot, c).await,
        "blackjack" if bot.has("economy") => economy::on_button(ctx, bot, c).await,
        "game" if bot.has("games") => games::on_button(ctx, bot, c).await,
        "cards" if bot.has("cards") => cards::on_button(ctx, bot, c).await,
        "adventure" if bot.has("adventure") => adventure::on_button(ctx, bot, c).await,
        "pets" if bot.has("pets") => pets::on_button(ctx, bot, c).await,
        "fishing" if bot.has("fishing") => fishing::on_button(ctx, bot, c).await,
        "confess" if bot.has("confess") => confess::on_button(ctx, bot, c).await,
        _ => kit::whisper(ctx, c, tr("Dieses Modul ist nicht aktiv.")).await,
    }
}

async fn modal(ctx: &Context, bot: &Bot, m: &ModalInteraction) -> serenity::Result<()> {
    match m.data.custom_id.split(':').next().unwrap_or_default() {
        "ticket" if bot.has("tickets") => tickets::on_modal(ctx, bot, m).await,
        "apply" if bot.has("applications") => applications::on_modal(ctx, bot, m).await,
        "embed" if bot.has("custom") => custom::on_modal(ctx, m).await,
        "game" if bot.has("games") => games::on_modal(ctx, bot, m).await,
        "confess" if bot.has("confess") => confess::on_modal(ctx, bot, m).await,
        _ => kit::whisper_modal(ctx, m, tr("Dieses Modul ist nicht aktiv.")).await,
    }
}

/// Zeitgesteuerte Aufgaben aller Module. Endet mit der Runtime des Bots.
async fn clock(ctx: Context, bot: Arc<Bot>) {
    let mut every = tokio::time::interval(Duration::from_secs(5));
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut last = Instant::now();
    let mut minutes = 0u32;
    let mut round = privacy::Round::default();
    loop {
        every.tick().await;
        if bot.has("custom") {
            custom::tick(&ctx, &bot).await;
            sticky::tick(&ctx, &bot).await;
        }
        if bot.has("community") {
            community::tick(&ctx, &bot).await;
        }
        if bot.has("events") {
            events::tick(&ctx, &bot).await;
        }
        if bot.has("voice") {
            recording::tick(&ctx, &bot).await;
        }
        privacy::tick(&ctx, &bot, &mut round).await;
        if last.elapsed() < Duration::from_secs(60) {
            continue;
        }
        last = Instant::now();
        minutes += 1;
        privacy::on_minute(&ctx, &bot).await;
        bot.store().chats.expire();
        if bot.has("levels") {
            levels::on_minute(&ctx, &bot).await;
        }
        if bot.has("music") {
            music::on_minute(&ctx, &bot).await;
        }
        if bot.has("voice") {
            rooms::on_minute(&ctx, &bot).await;
        }
        if bot.has("channels") {
            channels::on_minute(&ctx, &bot, minutes).await;
        }
        if bot.has("temproles") {
            temproles::on_minute(&ctx, &bot).await;
        }
        if bot.has("daily") {
            daily::on_minute(&ctx, &bot).await;
        }
        if bot.has("confess") {
            confess::on_minute(&bot);
        }
        if bot.has("bump") {
            bump::on_minute(&ctx, &bot).await;
        }
        if bot.has("stats") {
            stats::on_minute(&ctx, &bot);
            if minutes % 10 == 1 {
                stats::on_ten_minutes(&ctx, &bot).await;
            }
        }
    }
}

/// Zu welchem Modul ein Befehl gehoert; `None` = immer verfuegbar.
fn module_of(command: &str) -> Option<&'static str> {
    Some(match command {
        "ping" | "serverinfo" | "userinfo" | "roll" => "ping",
        "rules" => "rules",
        "giveaway" => "giveaway",
        "reactionrole" | "rolepanel" => "reaction",
        "timeout" | "untimeout" | "clear" | "kick" | "ban" | "unban" | "warn" | "slowmode"
        | "lock" | "unlock" | "nick" => "moderation",
        "automod" => "automod",
        "logs" => "logs",
        "antiraid" | "verify" => "protection",
        "ticket" => "tickets",
        "command" | "autoreply" | "embed" | "schedule" | "sticky" => "custom",
        "apply" => "applications",
        "modmail" => "modmail",
        "backup" => "backup",
        "rank" | "leaderboard" | "level" => "levels",
        "starboard" | "birthday" | "suggestion" | "remind" | "afk" => "community",
        "invites" | "activity" | "counter" => "stats",
        "event" | "events" => "events",
        "room" | "tts" | "record" => "voice",
        "money" | "shop" | "casino" => "economy",
        "game" | "counting" | "meme" => "games",
        "cards" => "cards",
        "adventure" => "adventure",
        "pet" => "pets",
        "fishing" => "fishing",
        "feed" => "feeds",
        "translate" | translate::MENU => "translate",
        "ai" => "ai",
        "poll" => "poll",
        "autochannel" => "channels",
        "temprole" => "temproles",
        "question" => "daily",
        "confess" => "confess",
        "bumps" => "bump",
        "welcome" => "welcome",
        "upload" | "play" | "pause" | "resume" | "skip" | "stop" | "queue" | "volume" | "loop"
        | "shuffle" | "seek" | "remove" | "nowplaying" | "playlist" | "dj" | "sound"
        | "autoplay" | "stay" | "lyrics" => "music",
        _ => return None,
    })
}

/// Namen, die eigene Befehle eines Servers nicht überdecken dürfen.
fn reserved(name: &str) -> bool {
    module_of(name).is_some() || matches!(name, "help" | "menu" | "setup" | "manage" | "privacy")
}

async fn dispatch(ctx: &Context, bot: &Bot, cmd: &CommandInteraction) -> serenity::Result<()> {
    let module = module_of(&cmd.data.name);
    // Discord kann noch Befehle eines frueheren Laufs anzeigen.
    if module.is_some_and(|m| !bot.has(m)) {
        return reply(ctx, cmd, tr("Dieses Modul ist nicht aktiv."), true).await;
    }
    let Some(guild) = cmd.guild_id else {
        return reply(
            ctx,
            cmd,
            tr("Dieser Befehl funktioniert nur auf einem Server."),
            true,
        )
        .await;
    };
    // Nur eigene Befehle und Sounds sind auf einem einzelnen Server registriert.
    if cmd.data.guild_id.is_some() {
        if bot.has("custom") {
            if let Some(done) = custom::run(ctx, bot, cmd, guild).await {
                return done;
            }
        }
        if bot.has("music") {
            return music::own_command(ctx, bot, cmd, guild).await;
        }
        return reply(ctx, cmd, tr("Dieses Modul ist nicht aktiv."), true).await;
    }
    if cmd.data.name == "menu" {
        return menu::open(ctx, bot, cmd).await;
    }
    if cmd.data.name == "privacy" {
        return privacy::command(ctx, bot, cmd, guild).await;
    }
    if cmd.data.name == "setup" {
        return setup::command(ctx, bot, cmd, guild).await;
    }
    match module {
        Some("giveaway") => giveaway::command(ctx, bot, cmd, guild).await,
        Some("reaction") if cmd.data.name == "rolepanel" => {
            panels::command(ctx, bot, cmd, guild).await
        }
        Some("reaction") => reaction::command(ctx, bot, cmd, guild).await,
        Some("music") => music::command(ctx, bot, cmd, guild).await,
        Some("welcome") => welcome::command(ctx, bot, cmd, guild).await,
        Some("moderation") => match cmd.data.name.as_str() {
            "timeout" | "untimeout" | "clear" => moderation::command(ctx, cmd, guild).await,
            _ => cases::command(ctx, bot, cmd, guild).await,
        },
        Some("poll") => poll::command(ctx, cmd).await,
        Some("automod") => automod::command(ctx, cmd, guild).await,
        Some("logs") => logs::command(ctx, bot, cmd, guild).await,
        Some("protection") => protection::command(ctx, bot, cmd, guild).await,
        Some("tickets") => tickets::command(ctx, bot, cmd, guild).await,
        Some("applications") => applications::command(ctx, bot, cmd, guild).await,
        Some("modmail") => modmail::command(ctx, bot, cmd, guild).await,
        Some("custom") if cmd.data.name == "sticky" => sticky::command(ctx, bot, cmd, guild).await,
        Some("custom") => custom::command(ctx, bot, cmd, guild).await,
        Some("backup") => backup::command(ctx, bot, cmd, guild).await,
        Some("levels") => levels::command(ctx, bot, cmd, guild).await,
        Some("community") => community::command(ctx, bot, cmd, guild).await,
        Some("stats") => stats::command(ctx, bot, cmd, guild).await,
        Some("events") => events::command(ctx, bot, cmd, guild).await,
        Some("voice") => rooms::command(ctx, bot, cmd, guild).await,
        Some("economy") => economy::command(ctx, bot, cmd, guild).await,
        Some("games") => games::command(ctx, bot, cmd, guild).await,
        Some("cards") => cards::command(ctx, bot, cmd, guild).await,
        Some("adventure") => adventure::command(ctx, bot, cmd, guild).await,
        Some("pets") => pets::command(ctx, bot, cmd, guild).await,
        Some("fishing") => fishing::command(ctx, bot, cmd, guild).await,
        Some("feeds") => feeds::command(ctx, bot, cmd, guild).await,
        Some("translate") => translate::command(ctx, bot, cmd, guild).await,
        Some("ai") => ai::command(ctx, bot, cmd, guild).await,
        Some("channels") => channels::command(ctx, bot, cmd, guild).await,
        Some("temproles") => temproles::command(ctx, bot, cmd, guild).await,
        Some("daily") => daily::command(ctx, bot, cmd, guild).await,
        Some("confess") => confess::command(ctx, bot, cmd, guild).await,
        Some("bump") => bump::command(ctx, bot, cmd, guild).await,
        _ => basic::command(ctx, bot, cmd, guild).await,
    }
}

fn commands(bot: &Bot) -> Vec<CreateCommand> {
    let mut all = basic::commands(bot);
    all.push(slash("menu", "Öffnet dein persönliches Hauptmenü"));
    all.push(privacy::definition());
    all.push(setup::definition());
    all.extend(manage::definition(bot));
    if bot.has("giveaway") {
        all.push(giveaway::definition());
    }
    if bot.has("reaction") {
        all.push(reaction::definition());
        all.push(panels::definition());
    }
    if bot.has("music") {
        all.extend(music::definitions());
    }
    if bot.has("moderation") {
        all.extend(moderation::definitions());
        all.extend(cases::definitions());
    }
    if bot.has("poll") {
        all.push(poll::definition());
    }
    if bot.has("welcome") {
        all.push(welcome::definition());
    }
    type Definitions = fn() -> Vec<CreateCommand>;
    let more: [(&str, Definitions); 28] = [
        ("applications", || vec![applications::definition()]),
        ("modmail", || vec![modmail::definition()]),
        ("custom", || vec![sticky::definition()]),
        ("automod", || vec![automod::definition()]),
        ("logs", || vec![logs::definition()]),
        ("protection", protection::definitions),
        ("tickets", || vec![tickets::definition()]),
        ("custom", custom::definitions),
        ("backup", || vec![backup::definition()]),
        ("levels", levels::definitions),
        ("community", community::definitions),
        ("stats", stats::definitions),
        ("events", events::definitions),
        ("voice", rooms::definitions),
        ("economy", economy::definitions),
        ("games", games::definitions),
        ("cards", || vec![cards::definition()]),
        ("feeds", || vec![feeds::definition()]),
        ("translate", translate::definitions),
        ("ai", || vec![ai::definition()]),
        ("adventure", || vec![adventure::definition()]),
        ("pets", || vec![pets::definition()]),
        ("fishing", || vec![fishing::definition()]),
        ("channels", || vec![channels::definition()]),
        ("temproles", || vec![temproles::definition()]),
        ("daily", || vec![daily::definition()]),
        ("confess", || vec![confess::definition()]),
        ("bump", || vec![bump::definition()]),
    ];
    for (module, definitions) in more {
        if bot.has(module) {
            all.extend(definitions());
        }
    }
    // `dm_permission` ist abgekuendigt, `contexts` der Nachfolger.
    all.into_iter()
        .map(|c| c.contexts(vec![serenity::all::InteractionContext::Guild]))
        .collect()
}

fn slash(name: &str, description: &str) -> CreateCommand {
    CreateCommand::new(name).description(description)
}

/// Pflichtoption; `.required(false)` macht sie optional.
fn option(kind: CommandOptionType, name: &str, description: &str) -> CreateCommandOption {
    CreateCommandOption::new(kind, name, description).required(true)
}

fn subcommand(name: &str, description: &str) -> CreateCommandOption {
    CreateCommandOption::new(CommandOptionType::SubCommand, name, description)
}

fn str_arg<'a>(options: &[ResolvedOption<'a>], name: &str) -> &'a str {
    options
        .iter()
        .find_map(|o| match o.value {
            ResolvedValue::String(s) if o.name == name => Some(s),
            _ => None,
        })
        .unwrap_or_default()
}

fn int_arg(options: &[ResolvedOption<'_>], name: &str) -> Option<i64> {
    options.iter().find_map(|o| match o.value {
        ResolvedValue::Integer(i) if o.name == name => Some(i),
        _ => None,
    })
}

/// Erster Unterbefehl samt Optionen.
fn sub_args(options: Vec<ResolvedOption<'_>>) -> (&str, Vec<ResolvedOption<'_>>) {
    match options.into_iter().next() {
        Some(ResolvedOption {
            name,
            value: ResolvedValue::SubCommand(inner),
            ..
        }) => (name, inner),
        _ => ("", Vec::new()),
    }
}

fn top_position(guild: &PartialGuild, roles: &[RoleId]) -> u16 {
    roles
        .iter()
        .filter_map(|r| guild.roles.get(r))
        .map(|r| r.position)
        .max()
        .unwrap_or(0)
}

fn no_mentions() -> CreateAllowedMentions {
    CreateAllowedMentions::new()
}

async fn reply(
    ctx: &Context,
    cmd: &CommandInteraction,
    text: impl Into<String>,
    private: bool,
) -> serenity::Result<()> {
    let message = CreateInteractionResponseMessage::new()
        .content(text)
        .ephemeral(private)
        .allowed_mentions(no_mentions());
    cmd.create_response(ctx, CreateInteractionResponse::Message(message))
        .await
}

/// Antwort nach `defer`/`defer_ephemeral`.
async fn finish(
    ctx: &Context,
    cmd: &CommandInteraction,
    text: impl Into<String>,
) -> serenity::Result<()> {
    let edit = EditInteractionResponse::new()
        .content(text)
        .allowed_mentions(no_mentions());
    cmd.edit_response(ctx, edit).await.map(drop)
}

/// Kuerzt auf `max` Zeichen.
fn shorten(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    text.chars().take(max - 1).chain(['…']).collect()
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::manager::{Bot, MODULES};

    fn names(modules: &[&str]) -> Vec<String> {
        let bot = Bot::for_test(modules);
        commands(&bot)
            .iter()
            .map(|c| {
                serde_json::to_value(c).unwrap()["name"]
                    .as_str()
                    .unwrap()
                    .to_owned()
            })
            .collect()
    }

    #[test]
    fn only_enabled_modules_register_commands() {
        assert_eq!(names(&[]), ["help", "menu", "privacy", "setup"]);
        assert_eq!(
            names(&["rules"]),
            ["help", "rules", "menu", "privacy", "setup"]
        );
        let all = names(&MODULES);
        assert!((33..=100).contains(&all.len()), "{}", all.len());
        assert!(all.iter().all(|name| reserved(name)));
        let unique: HashSet<_> = all.iter().collect();
        assert_eq!(unique.len(), all.len());
        for module in MODULES {
            for name in names(&[module])
                .iter()
                .filter(|n| !["help", "menu", "privacy", "setup", "manage"].contains(&n.as_str()))
            {
                assert_eq!(module_of(name), Some(module));
                assert!(all.contains(name));
            }
        }
    }

    /// Ein Befehl ist für alle sichtbar, wenn Discord kein Recht des Teams verlangt.
    fn is_public(c: &serde_json::Value) -> bool {
        let need = c["default_member_permissions"].as_str();
        need.is_none_or(|p| p == serenity::all::Permissions::SEND_POLLS.bits().to_string())
    }

    #[test]
    fn members_only_see_what_they_may_use() {
        let mut public = vec![];
        for c in commands(&Bot::for_test(&MODULES)) {
            let c = serde_json::to_value(c).unwrap();
            if is_public(&c) {
                assert!(!c.to_string().contains("verwalten)"), "{c}");
                public.push(c["name"].as_str().unwrap().to_owned());
            }
        }
        assert!(public.len() <= 57, "{} {public:?}", public.len());
        for hidden in ["manage", "setup", "event", "ban", "stay", "level"] {
            assert!(!public.iter().any(|n| n == hidden), "{hidden}");
        }
    }

    #[test]
    fn help_lists_every_command_for_the_right_people() {
        let words = |text: &str| -> HashSet<String> {
            let parts = text.split(['`', ' ', ',', '\n']);
            let names = parts.filter_map(|p| p.strip_prefix('/'));
            names.map(str::to_owned).collect()
        };
        for module in MODULES {
            let bot = Bot::for_test(&[module]);
            let public = words(&basic::help(&bot, &[module], false));
            let all = words(&basic::help(&bot, &[module], true));
            for c in commands(&bot) {
                let c = serde_json::to_value(c).unwrap();
                let name = c["name"].as_str().unwrap();
                if ["help", "menu", "privacy", "setup"].contains(&name) || c["type"] == 3 {
                    continue;
                }
                assert!(all.contains(name), "{module}: {name}");
                assert_eq!(public.contains(name), is_public(&c), "{module}: {name}");
            }
        }
    }

    #[test]
    fn command_definitions_respect_discord_limits() {
        fn check(v: &serde_json::Value) {
            let name = v["name"].as_str().unwrap();
            assert!(
                (1..=32).contains(&name.len())
                    && name
                        .chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'),
                "{name}"
            );
            let description = v["description"].as_str().unwrap();
            assert!(
                (1..=100).contains(&description.chars().count()),
                "{description}"
            );
            let empty = Vec::new();
            let options = v["options"].as_array().unwrap_or(&empty);
            assert!(options.len() <= 25, "{name}");
            // Pflichtoptionen muessen vor optionalen stehen.
            let required: Vec<bool> = options
                .iter()
                .map(|o| o["required"].as_bool().unwrap_or(false))
                .collect();
            assert!(required.windows(2).all(|w| w[0] || !w[1]), "{name}");
            options.iter().for_each(check);
        }
        /// Namen, Beschreibungen und Auswahlwerte zählen zusammen.
        fn size(v: &serde_json::Value) -> usize {
            let own = ["name", "description", "value"].iter();
            let own = own.filter_map(|key| v[key].as_str());
            let own: usize = own.map(|t| t.chars().count()).sum();
            let parts = ["options", "choices"].iter();
            let parts = parts.filter_map(|key| v[key].as_array()).flatten();
            own + parts.map(size).sum::<usize>()
        }
        for c in commands(&Bot::for_test(&MODULES)) {
            let c = serde_json::to_value(c).unwrap();
            assert!(size(&c) <= 8000, "{}", c["name"]);
            // Einträge im Kontextmenü haben nur einen Namen, dafür mit Großbuchstaben.
            match c["type"].as_u64() {
                Some(3) => assert!(c["name"].as_str().unwrap().chars().count() <= 32),
                _ => check(&c),
            }
        }
    }
}
