//! Direkte Audiolinks und lokale Bibliothek für Plattformlinks.

use crate::discord::tr;
mod audio;
pub(crate) mod cookies;
mod library;
pub(crate) mod logins;
mod player;
pub(super) mod playlists;
pub(crate) mod remote;
mod rights;
pub(super) mod search;
pub(super) mod shelves;
mod sources;
pub(super) mod tone;
pub(super) use player::{connect, listeners};
pub use player::{Players, Saved};
pub(super) use search::{ffmpeg_version, has_ffmpeg};
pub(super) use sources::{has_ytdlp, ytdlp_version};
pub(crate) use sources::{parse_source, probe, Probe};
/// Hier liegen Sounds, Uploads und geladene Titel.
pub(super) fn folder() -> std::path::PathBuf {
    library::root()
}
pub(crate) mod sounds;
pub(super) mod upload;

use std::{
    collections::{HashSet, VecDeque},
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::Arc,
    time::Duration,
};

use reqwest::{
    dns::{Addrs, Name, Resolve, Resolving},
    redirect, Client, Url,
};
use serde::{Deserialize, Deserializer, Serialize};
use serenity::all::{
    Builder, ChannelId, CommandInteraction, CommandOptionType, ComponentInteraction, Context,
    CreateActionRow, CreateAutocompleteResponse, CreateCommand, CreateCommandOption,
    CreateEmbedFooter, CreateInteractionResponse, CreateInteractionResponseMessage,
    EditInteractionResponse, GuildId, InteractionId, Member, ModalInteraction, Permissions,
    ResolvedValue, RoleId, UserId, VoiceState,
};
use songbird::Call;
use tokio::sync::Mutex;

use super::{
    int_arg, kit::bool_arg, net, no_mentions, option, settings::Places, shorten, slash, str_arg,
    Store,
};
use crate::manager::{lock, Bot};
use audio::{Tone, EFFECTS, LEVELS, MAX_VOLUME};
use cookies::Owner;
use player::{clock, label, target, Item, Player, Repeat};
use rights::{Rights, Task, MAX_DJS};
use sources::{Entry, Titled};

const MAX_QUEUE: usize = 50;
/// So viele Titel einer Playlist liegen im Voraus bereit.
const AHEAD: usize = 3;
const NOTHING_PLAYS: &str = "Es läuft gerade nichts.";
const NOT_DJ: &str = "Die Musik steuert hier nur die DJ-Rolle. Mit `/skip` kannst du abstimmen.";

pub fn definitions() -> Vec<CreateCommand> {
    let choice = |id, text, names: Vec<&str>| {
        names.iter().fold(
            option(CommandOptionType::String, id, text),
            |option, name| option.add_string_choice(*name, *name),
        )
    };
    let levels = || LEVELS.iter().map(|(name, _)| *name).collect();
    vec![
        slash(
            "play",
            "Spielt einen Link oder einen Titel aus der Bibliothek",
        )
        .add_option(
            option(
                CommandOptionType::String,
                "url",
                "Suchtext oder Link: Video, Playlist, Kanal, Livestream oder Audiodatei",
            )
            .max_length(1000),
        ),
        slash(
            "upload",
            "Eigene Datei für diesen Server speichern und im Sprachkanal abspielen",
        )
        .add_option(option(
            CommandOptionType::Attachment,
            "datei",
            "Eigene Audio- oder Videodatei, maximal 25 MiB",
        ))
        .add_option(
            option(
                CommandOptionType::String,
                "link",
                "Optionaler YouTube- oder Spotify-Link für spätere Wiedergabe",
            )
            .required(false)
            .max_length(1000),
        ),
        slash("pause", "Pausiert die Wiedergabe"),
        slash("resume", "Setzt die Wiedergabe fort"),
        slash("skip", "Überspringt den aktuellen Titel oder stimmt dafür"),
        slash("stop", "Leert die Warteschlange und verlässt den Kanal"),
        slash("queue", "Zeigt die Warteschlange"),
        slash(
            "nowplaying",
            "Zeigt den laufenden Titel mit Steuerung neu an",
        ),
        slash("loop", "Wiederholt den Titel oder die Warteschlange").add_option(choice(
            "modus",
            "Was wiederholt wird",
            Repeat::NAMES.to_vec(),
        )),
        slash("shuffle", "Mischt die Warteschlange"),
        slash("seek", "Springt zu einer Stelle im Titel").add_option(
            option(
                CommandOptionType::String,
                "stelle",
                "Zum Beispiel 1:30, 90, +30 oder -15",
            )
            .max_length(12),
        ),
        slash("remove", "Entfernt einen Titel aus der Warteschlange").add_option(
            option(CommandOptionType::Integer, "nummer", "Nummer aus /queue").min_int_value(1),
        ),
        slash(
            "volume",
            "Lautstärke, Bass, Höhen und Effekte, ohne Angabe mit Schaltflächen",
        )
        .add_option(
            option(
                CommandOptionType::Integer,
                "prozent",
                "0 bis 200, Standard: 100 (Originalqualität)",
            )
            .required(false)
            .min_int_value(0)
            .max_int_value(MAX_VOLUME.into()),
        )
        .add_option(choice("bass", "Verstärkt den Bass", levels()).required(false))
        .add_option(choice("hoehen", "Verstärkt die Höhen", levels()).required(false))
        .add_option(
            choice(
                "effekt",
                "Nightcore und Slowed gelten nicht für Livestreams",
                EFFECTS.iter().map(|(name, _)| *name).collect(),
            )
            .required(false),
        )
        .add_option(
            option(
                CommandOptionType::Boolean,
                "standard",
                "Den Klang als Standard für diesen Server merken oder vergessen",
            )
            .required(false),
        ),
        slash("dj", "Legt fest, wer die Musik steuern darf")
            .default_member_permissions(Permissions::MANAGE_GUILD)
            .set_options(vec![
                option(
                    CommandOptionType::Role,
                    "rolle",
                    "Leer lassen: Alle dürfen steuern",
                )
                .required(false),
                option(CommandOptionType::Role, "rolle2", "Weitere Rolle").required(false),
                option(CommandOptionType::Role, "rolle3", "Weitere Rolle").required(false),
            ]),
        slash(
            "autoplay",
            "Spielt ähnliche Titel weiter, wenn die Warteschlange leer ist",
        )
        .add_option(option(CommandOptionType::Boolean, "an", "Einschalten?")),
        slash("stay", "Der Bot bleibt dauerhaft in deinem Sprachkanal")
            .default_member_permissions(Permissions::MANAGE_GUILD)
            .add_option(option(CommandOptionType::Boolean, "an", "Einschalten?"))
            .add_option(
                option(
                    CommandOptionType::String,
                    "link",
                    "Läuft, wenn sonst nichts läuft, zum Beispiel ein Radio",
                )
                .required(false)
                .max_length(1000),
            ),
        slash("lyrics", "Zeigt den Songtext").add_option(
            option(
                CommandOptionType::String,
                "titel",
                "Leer lassen für den laufenden Titel",
            )
            .required(false)
            .max_length(200),
        ),
        playlists::definition(),
        sounds::definition(),
    ]
}

pub fn manage() -> Vec<CreateCommandOption> {
    vec![sounds::manage()]
}

pub async fn command(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    let request = Request::command(bot, cmd, guild);
    let options = cmd.data.options();
    let name = cmd.data.name.as_str();
    let value = match name {
        "upload" => return upload::handle(ctx, cmd, &request).await,
        "sound" => return sounds::command(ctx, cmd, &request).await,
        "playlist" => return playlists::command(ctx, cmd, &request).await,
        "volume" => return tone::command(ctx, cmd, &request).await,
        "dj" => {
            let mut djs = vec![];
            for option in &options {
                if let ResolvedValue::Role(role) = option.value {
                    if !djs.contains(&role.id) {
                        djs.push(role.id);
                    }
                }
            }
            request.defer(ctx, true).await?;
            let roles: Vec<_> = djs.iter().map(|role| format!("<@&{role}>")).collect();
            let roles = roles.join(", ");
            let text = match djs.is_empty() {
                false => say!("🎧 DJs sind jetzt {roles}. Sie und die Serververwaltung steuern die Musik, andere stimmen mit `/skip` ab. Einzelne Rechte stellst du im Dashboard ein." | "🎧 The DJs are now {roles}. They and the server managers control the music, others vote with `/skip`. You can set individual rights in the dashboard."),
                true => tr("Alle im Sprachkanal dürfen die Musik steuern.").into(),
            };
            lock(&request.player().settings).djs = djs;
            return request.say(ctx, text).await;
        }
        "autoplay" => {
            let on = bool_arg(&options, "an").unwrap_or(true);
            request.defer(ctx, false).await?;
            let present = request
                .user_channel(ctx)
                .map(|c| listeners(&ctx.cache, guild, c));
            if let Err(text) = request.check(Task::Queue, &present.unwrap_or_default()) {
                return request.say(ctx, text).await;
            }
            lock(&request.player().settings).autoplay = on;
            let text = match on {
                true => tr("♾️ Ist die Warteschlange leer, suche ich ähnliche Titel."),
                false => tr("Autoplay ist aus."),
            };
            return request.say(ctx, text).await;
        }
        "stay" => {
            let on = bool_arg(&options, "an").unwrap_or(true);
            return request.stay(ctx, on, str_arg(&options, "link")).await;
        }
        "lyrics" => return request.lyrics(ctx, str_arg(&options, "titel")).await,
        "remove" => int_arg(&options, "nummer").map_or(String::new(), |n| n.to_string()),
        "loop" => str_arg(&options, "modus").into(),
        "seek" => str_arg(&options, "stelle").into(),
        _ => str_arg(&options, "url").into(),
    };
    request.run(ctx, name, &value, false).await
}

/// Eigener Befehl eines Servers vom Soundboard.
pub async fn own_command(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    sounds::play(ctx, &Request::command(bot, cmd, guild), &cmd.data.name).await
}

pub async fn autocomplete(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
) -> serenity::Result<()> {
    let (Some(guild), Some(typed)) = (cmd.guild_id, cmd.data.autocomplete()) else {
        return Ok(());
    };
    let typed = typed.value.to_lowercase();
    let user = ctx.cache.current_user().id;
    let names = match cmd.data.name.as_str() {
        "sound" => sounds::names_for(user, guild).await,
        _ => playlists::names_for(&bot.store(), guild, cmd.user.id),
    };
    let mut choices = CreateAutocompleteResponse::new();
    let fits = |name: &&String| name.to_lowercase().contains(&typed);
    for name in names.iter().filter(fits).take(25) {
        choices = choices.add_string_choice(name, name);
    }
    cmd.create_response(ctx, CreateInteractionResponse::Autocomplete(choices))
        .await
}

/// Spielt den Begrüßungssound eines Mitglieds, das einen Kanal betritt.
pub async fn on_voice(ctx: &Context, bot: &Bot, old: Option<&VoiceState>, new: &VoiceState) {
    let (Some(guild), Some(channel)) = (new.guild_id, new.channel_id) else {
        return;
    };
    // Auch Stummschalten und Kamera melden sich hier.
    if old.is_some_and(|o| o.channel_id == Some(channel))
        || new.member.as_ref().is_some_and(|m| m.user.bot)
    {
        return;
    }
    let afk = ctx
        .cache
        .guild(guild)
        .and_then(|g| g.afk_metadata.as_ref().map(|a| a.afk_channel_id));
    if afk == Some(channel) {
        return;
    }
    let Some(name) = bot.store().music.get(guild).intro(new.user_id) else {
        return;
    };
    sounds::intro(ctx, bot, guild, channel, &name).await;
}

/// Einstellungen der Musik für die Weboberfläche.
///
/// Alle Angaben sind Pflicht: Eine noch offene ältere Seite nähme dem Server sonst
/// unbemerkt seine Rechte.
#[derive(Serialize, Deserialize)]
pub struct Form {
    /// Leer: Alle gelten als DJ.
    djs: Vec<RoleId>,
    rights: Rights,
    /// Klang, mit dem jede Wiedergabe beginnt. `null` behält den letzten.
    #[serde(deserialize_with = "given")]
    standard: Option<Tone>,
    autoplay: bool,
    /// Sprachkanal, in dem der Bot dauerhaft bleibt.
    home: Option<ChannelId>,
    /// Läuft dort, wenn sonst nichts läuft.
    link: String,
}

/// Anders als sonst bei `Option` darf die Angabe nicht fehlen.
fn given<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Tone>, D::Error> {
    Option::deserialize(from)
}

pub fn form(store: &Store, guild: GuildId) -> Form {
    let player = store.music.get(guild);
    let settings = lock(&player.settings);
    let home = settings.home.as_ref();
    Form {
        djs: settings.djs.clone(),
        rights: settings.rights,
        standard: settings.standard.map(Tone::from),
        autoplay: settings.autoplay,
        home: home.map(|h| h.channel),
        link: home.and_then(|h| h.link.clone()).unwrap_or_default(),
    }
}

pub fn apply(store: &Store, guild: GuildId, form: Form, places: &Places) -> Result<(), String> {
    if form.djs.len() > MAX_DJS {
        return Err(say!(
            "Höchstens {MAX_DJS} DJ-Rollen je Server." | "At most {MAX_DJS} DJ roles per server."
        ));
    }
    let mut seen = HashSet::new();
    for role in &form.djs {
        places.role(Some(*role))?;
        if !seen.insert(role) {
            return Err(tr("Eine Rolle steht doppelt in der Liste.").into());
        }
    }
    let standard = match &form.standard {
        None => None,
        Some(tone) => Some(tone.read().ok_or(tr("Diesen Klang gibt es nicht."))?),
    };
    places.voice(form.home)?;
    let link = match form.link.trim() {
        "" => None,
        link => Some(
            parse_url(link)
                .ok_or(tr("Der Link ist ungültig."))?
                .to_string(),
        ),
    };
    let player = store.music.get(guild);
    player.set_standard(standard);
    let mut settings = lock(&player.settings);
    settings.djs = form.djs;
    settings.rights = form.rights;
    settings.autoplay = form.autoplay;
    let home = form.home.map(|channel| player::Home { channel, link });
    let restart = home.is_some() && home != settings.home;
    settings.home = home;
    drop(settings);
    if restart {
        player.resume_radio();
    }
    Ok(())
}

pub(super) struct Request<'a> {
    pub bot: &'a Bot,
    pub id: InteractionId,
    pub token: &'a str,
    pub user: UserId,
    pub member: Option<&'a Member>,
    pub channel_id: ChannelId,
    pub guild: GuildId,
}

/// Titel eines Videos ohne Zusätze wie „(Official Video)“, die keine Suche findet.
fn song(title: &str) -> String {
    let mut depth = 0;
    let kept = title.chars().filter(|c| match c {
        '(' | '[' | '{' => {
            depth += 1;
            false
        }
        ')' | ']' | '}' => {
            depth = (depth - 1).max(0);
            false
        }
        _ => depth == 0,
    });
    let kept: String = kept.collect();
    let kept = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    if kept.is_empty() {
        title.trim().to_owned()
    } else {
        kept
    }
}

/// Titel eines laufenden Livestreams, `None`, wenn der Kanal nicht sendet.
pub(super) async fn live_title(owner: Owner, link: &str) -> Result<Option<String>, String> {
    sources::live_title(owner, link).await
}

/// Löscht Sounds, hochgeladene Musik und Cookies eines Servers, den der Bot verlassen hat.
pub async fn forget_files(me: UserId, bot: &Bot, guild: GuildId) {
    sounds::forget_files(me, guild).await;
    upload::forget_files(me, guild).await;
    let owner = Owner::new(&bot.id, guild);
    // Den Grund eines Fehlers hält `cookies` selbst fest.
    let work = move || cookies::remove_guild(&library::root(), owner);
    let _ = tokio::task::spawn_blocking(work).await;
}

/// Kehrt in Kanäle zurück, in denen der Bot dauerhaft bleiben soll.
pub async fn on_minute(ctx: &Context, bot: &Bot) {
    let Some(voice) = songbird::get(ctx).await else {
        return;
    };
    let store = bot.store();
    for (guild, home) in store.music.homes() {
        if store.music.get(guild).lost().is_some() {
            // Der Player stellt die Verbindung schon selbst wieder her.
            continue;
        }
        let connected = match voice.get(guild) {
            Some(call) => call.lock().await.current_channel().is_some(),
            None => false,
        };
        let exists = ctx
            .cache
            .guild(guild)
            .is_some_and(|g| g.channels.contains_key(&home));
        if !connected && exists {
            if let Err(e) = connect(ctx, bot, guild, home, false).await {
                tracing::warn!(bot = %bot.id, "Dauerbetrieb: {e}");
            }
        }
    }
}

/// Nötige Stimmen: mehr als die Hälfte der Zuhörer.
fn majority(listeners: usize) -> usize {
    listeners / 2 + 1
}

impl<'a> Request<'a> {
    pub fn command(bot: &'a Bot, cmd: &'a CommandInteraction, guild: GuildId) -> Self {
        Self {
            bot,
            id: cmd.id,
            token: &cmd.token,
            user: cmd.user.id,
            member: cmd.member.as_deref(),
            channel_id: cmd.channel_id,
            guild,
        }
    }
    pub fn button(bot: &'a Bot, c: &'a ComponentInteraction, guild: GuildId) -> Self {
        Self {
            bot,
            id: c.id,
            token: &c.token,
            user: c.user.id,
            member: c.member.as_ref(),
            channel_id: c.channel_id,
            guild,
        }
    }
    pub fn modal(bot: &'a Bot, m: &'a ModalInteraction, guild: GuildId) -> Self {
        Self {
            bot,
            id: m.id,
            token: &m.token,
            user: m.user.id,
            member: m.member.as_ref(),
            channel_id: m.channel_id,
            guild,
        }
    }
    fn player(&self) -> Arc<Player> {
        self.bot.store().music.get(self.guild)
    }
    fn owner(&self) -> Owner {
        Owner::new(&self.bot.id, self.guild)
    }
    fn scope(&self, ctx: &Context) -> String {
        upload::scope(ctx.cache.current_user().id, self.guild)
    }
    async fn finish(
        &self,
        ctx: &Context,
        text: impl Into<String>,
        rows: Vec<CreateActionRow>,
    ) -> serenity::Result<()> {
        EditInteractionResponse::new()
            .content(text)
            .allowed_mentions(no_mentions())
            .components(rows)
            .execute(ctx, self.token)
            .await
            .map(drop)
    }
    async fn say(&self, ctx: &Context, text: impl Into<String>) -> serenity::Result<()> {
        self.finish(ctx, text, vec![]).await
    }
    async fn defer(&self, ctx: &Context, private: bool) -> serenity::Result<()> {
        CreateInteractionResponse::Defer(CreateInteractionResponseMessage::new().ephemeral(private))
            .execute(ctx, (self.id, self.token))
            .await
    }
    fn user_channel(&self, ctx: &Context) -> Option<ChannelId> {
        let guild = ctx.cache.guild(self.guild)?;
        guild.voice_states.get(&self.user)?.channel_id
    }
    fn may(&self, permissions: Permissions) -> bool {
        let own = self.member.and_then(|m| m.permissions);
        own.is_some_and(|p| p.intersects(permissions | Permissions::ADMINISTRATOR))
    }

    /// Verbindung im Sprachkanal des Mitglieds. Der Bot tritt bei, wenn er frei ist.
    async fn join(&self, ctx: &Context) -> Result<Arc<Mutex<Call>>, &'static str> {
        let channel = self
            .user_channel(ctx)
            .ok_or(tr("Du musst in einem Sprachkanal sein."))?;
        connect(ctx, self.bot, self.guild, channel, false).await
    }
    pub async fn run(
        &self,
        ctx: &Context,
        name: &str,
        query: &str,
        private: bool,
    ) -> serenity::Result<()> {
        let query = query.trim();
        let search = name == "play" && !query.contains("://") && !sources::is_search(query);
        let private = private || search || matches!(name, "queue" | "nowplaying");
        self.defer(ctx, private).await?;
        if name == "play" {
            if let Err(text) = self.check(Task::Add, &[]) {
                return self.say(ctx, text).await;
            }
        }
        if search {
            return search::show(ctx, self, query).await;
        }
        // Schaltflächen ändern den Klang schrittweise.
        if matches!(name, "louder" | "quieter" | "bass" | "effect") {
            let text = match self.tune(ctx, &[(name, "")]).await {
                Ok(()) => self.player().effects.describe(),
                Err(text) => text.into(),
            };
            return self.say(ctx, text).await;
        }
        let guild = self.guild;
        let Some(voice) = songbird::get(ctx).await else {
            return self.say(ctx, tr("Musik ist nicht verfügbar.")).await;
        };
        let player = self.player();
        let call = voice.get(guild);
        let bot_channel = match &call {
            Some(c) => {
                let current = c.lock().await.current_channel();
                // Beim Neuverbinden ist der Bot kurz in keinem Kanal. Stopp gilt trotzdem.
                current
                    .map(|c| ChannelId::new(c.0.get()))
                    .or_else(|| player.lost())
            }
            None => None,
        };
        let mut present = vec![];

        if name != "queue" {
            let Some(channel) = self.user_channel(ctx) else {
                return self
                    .say(ctx, tr("Du musst in einem Sprachkanal sein."))
                    .await;
            };
            if bot_channel.is_some_and(|b| b != channel) {
                return self
                    .say(ctx, tr("Ich spiele gerade in einem anderen Sprachkanal."))
                    .await;
            }
            if name == "play" {
                return self.play(ctx, channel, query).await;
            }
            present = listeners(&ctx.cache, guild, channel);
        }
        let dj = self.check(Task::Skip, &present).is_ok();
        let allowed = rights::task(name).map_or(Ok(()), |task| self.check(task, &present));

        let Some(call) = call.filter(|_| bot_channel.is_some()) else {
            return self
                .say(ctx, allowed.err().unwrap_or(tr(NOTHING_PLAYS)))
                .await;
        };
        if let Err(text) = allowed {
            // Den eigenen Wunsch darf jeder zurücknehmen.
            let number = query.parse().unwrap_or(0);
            let own = name == "remove" && player.wished_by(&call, number).await == Some(self.user);
            if !own {
                return self.say(ctx, text).await;
            }
        }
        if name == "stop" {
            if player.home().is_some() {
                player.clear(&call).await;
                return self
                    .say(
                        ctx,
                        tr("⏹️ Wiedergabe beendet. Ich bleibe hier (`/stay an:False` ändert das)."),
                    )
                    .await;
            }
            player.leave(&voice, guild).await;
            return self.say(ctx, tr("⏹️ Wiedergabe beendet.")).await;
        }

        let queue = call.lock().await.queue().clone();
        let pending = player.pending();
        let Some(current) = queue.current() else {
            let text = match pending.len() {
                0 => tr(NOTHING_PLAYS).into(),
                n => say!(
                    "Der nächste Titel wird geladen, {n} warten."
                        | "The next title is loading, {n} are waiting."
                ),
            };
            return self.say(ctx, text).await;
        };
        let item = current.data::<Item>();
        let text = match name {
            "like" => self.like(&item),
            "pause" | "resume" => {
                let done = match name {
                    "pause" => queue.pause(),
                    _ => queue.resume(),
                };
                match (done, name) {
                    (Err(_), _) => tr("Der Titel ist bereits zu Ende."),
                    (_, "pause") => tr("⏸️ Pausiert."),
                    _ => tr("▶️ Weiter geht's."),
                }
                .into()
            }
            "skip" => self.skip(&current, &item, &present, dj),
            "nowplaying" => {
                player.announce_in(self.channel_id, true);
                tr("Die Anzeige erscheint gleich unten im Kanal.").into()
            }
            "loop" => player.set_repeat(&call, query).await.into(),
            "shuffle" => match player.shuffle(&call).await {
                0 => tr("Es gibt nichts zu mischen.").into(),
                n => say!("🔀 {n} Titel gemischt." | "🔀 Shuffled {n} titles."),
            },
            "remove" => match player.remove(&call, query.parse().unwrap_or(0), None).await {
                Some(title) => say!("🗑️ {title} entfernt." | "🗑️ {title} removed."),
                None => tr("Diese Nummer gibt es nicht. Schau in `/queue` nach.").into(),
            },
            "seek" => seek(&current, &item, query)
                .await
                .unwrap_or_else(|text| text),
            _ => {
                let mut lines = vec![];
                for (i, t) in queue.current_queue().iter().enumerate() {
                    let title = &t.data::<Item>().title;
                    lines.push(match i {
                        0 => format!("▶️ {title}"),
                        _ => format!("{i}. {title}"),
                    });
                }
                let first = lines.len();
                // Mehr passt nicht in eine Nachricht.
                let shown = pending.iter().take(25usize.saturating_sub(first));
                lines.extend(shown.enumerate().map(|(i, e)| {
                    let number = first + i;
                    format!("{number}. {}", label(e))
                }));
                let hidden = first + pending.len() - lines.len();
                if hidden > 0 {
                    lines.push(say!("… und {hidden} weitere" | "… and {hidden} more"));
                }
                shorten(&lines.join("\n"), 2000)
            }
        };
        player.refresh();
        self.say(ctx, text).await
    }

    /// Merkt den laufenden Titel bei den eigenen Favoriten.
    fn like(&self, item: &Item) -> String {
        let title = &item.title;
        let entry = item.entry.clone();
        let store = self.bot.store();
        match store
            .shelves
            .with(self.guild, |all| all.like(self.user, entry))
        {
            Ok(true) => say!(
                "⭐ {title} steht jetzt in deinen Favoriten. Abspielen mit `/playlist favorites`."
                    | "⭐ {title} is now in your favorites. Play them with `/playlist favorites`."
            ),
            Ok(false) => say!(
                "⭐ {title} ist schon in deinen Favoriten."
                    | "⭐ {title} is already in your favorites."
            ),
            Err(text) => text,
        }
    }

    async fn stay(&self, ctx: &Context, on: bool, link: &str) -> serenity::Result<()> {
        self.defer(ctx, true).await?;
        if !self.may(Permissions::MANAGE_GUILD) {
            return self
                .say(ctx, tr("Dafür brauchst du „Server verwalten“."))
                .await;
        }
        let player = self.player();
        if !on {
            lock(&player.settings).home = None;
            return self
                .say(ctx, tr("Ich gehe wieder, wenn niemand mehr zuhört."))
                .await;
        }
        let Some(channel) = self.user_channel(ctx) else {
            return self
                .say(ctx, tr("Du musst in einem Sprachkanal sein."))
                .await;
        };
        let link = match parse_url(link) {
            _ if link.trim().is_empty() => None,
            Some(url) => Some(url.to_string()),
            None => return self.say(ctx, tr("Der Link ist ungültig.")).await,
        };
        if let Err(e) = self.join(ctx).await {
            return self.say(ctx, e).await;
        }
        lock(&player.settings).home = Some(player::Home { channel, link });
        player.resume_radio();
        let text = say!(
            "🏠 Ich bleibe in <#{channel}>, auch nach einem Neustart."
                | "🏠 I'm staying in <#{channel}>, even after a restart."
        );
        self.say(ctx, text).await
    }

    async fn lyrics(&self, ctx: &Context, query: &str) -> serenity::Result<()> {
        self.defer(ctx, false).await?;
        let mut query = query.trim().to_owned();
        if query.is_empty() {
            let call = songbird::get(ctx).await.and_then(|v| v.get(self.guild));
            if let Some(call) = call {
                let current = call.lock().await.queue().current();
                query = current.map_or(query, |t| t.data::<Item>().entry.title.clone());
            }
        }
        if query.is_empty() {
            let text = tr("Es läuft nichts. Gib einen Titel an.");
            return self.say(ctx, text).await;
        }
        let link = net::link("https://lrclib.net/api/search", &[("q", &song(&query))]);
        let found = match net::json(&link).await {
            Ok(v) => v,
            Err(e) => return self.say(ctx, e).await,
        };
        let all = found.as_array().map(Vec::as_slice).unwrap_or_default();
        let hit = all
            .iter()
            .find_map(|s| Some((s, s["plainLyrics"].as_str()?)));
        let Some((song, text)) = hit else {
            let text = say!(
                "Zu `{}` gibt es keinen Songtext." | "There are no lyrics for `{}`.",
                super::kit::plain(&query, 100)
            );
            return self.say(ctx, text).await;
        };
        let name = |key: &str| song[key].as_str().unwrap_or("?").to_owned();
        let title = format!("📜 {} – {}", name("artistName"), name("trackName"));
        let embed =
            super::kit::embed(title, text).footer(CreateEmbedFooter::new(tr("Quelle: lrclib.net")));
        EditInteractionResponse::new()
            .embed(embed)
            .execute(ctx, self.token)
            .await
            .map(drop)
    }

    /// DJs und wer den Titel gewünscht hat überspringen sofort, sonst wird abgestimmt.
    fn skip(
        &self,
        track: &songbird::tracks::TrackHandle,
        item: &Item,
        present: &[UserId],
        dj: bool,
    ) -> String {
        if !dj && item.user != Some(self.user) {
            let mut votes = lock(&item.votes);
            votes.insert(self.user);
            let count = present.iter().filter(|u| votes.contains(u)).count();
            let needed = majority(present.len());
            if count < needed {
                return say!(
                    "🗳️ {count} von {needed} Stimmen zum Überspringen."
                        | "🗳️ {count} of {needed} votes to skip."
                );
            }
        }
        match track.stop() {
            Ok(()) => tr("⏭️ Übersprungen.").into(),
            Err(_) => tr("Der Titel ist bereits zu Ende.").into(),
        }
    }

    async fn play(&self, ctx: &Context, channel: ChannelId, query: &str) -> serenity::Result<()> {
        let Ok(client) = client() else {
            return self.say(ctx, tr("Musik ist nicht verfügbar.")).await;
        };
        let link = match parse_url(query) {
            Some(url) => url.to_string(),
            None if query.starts_with("local://") || sources::is_search(query) => query.to_owned(),
            None => return self.say(ctx, tr("Ungültiger Audiolink.")).await,
        };
        let mut pending = VecDeque::from([Entry::new(link)]);
        let track = match load(&client, self.owner(), &self.scope(ctx), &mut pending).await {
            Ok(track) => track,
            Err(Failed { text, item }) => {
                let rows = item.as_ref().map(upload::buttons).unwrap_or_default();
                return self.finish(ctx, text, rows).await;
            }
        };
        if pending.is_empty() {
            return self.enqueue(ctx, channel, track, "").await.map(drop);
        }
        let note = tr(" · weitere Titel der Liste folgen automatisch");
        if self.enqueue(ctx, channel, track, note).await? {
            self.player().queue_later(pending);
        }
        Ok(())
    }

    /// Liefert, ob der Titel jetzt in der Warteschlange steht.
    async fn enqueue(
        &self,
        ctx: &Context,
        channel: ChannelId,
        track: Titled,
        note: &str,
    ) -> serenity::Result<bool> {
        if self.user_channel(ctx) != Some(channel) {
            self.say(ctx, tr("Dein Sprachkanal hat sich geändert."))
                .await?;
            return Ok(false);
        }
        let player = self.player();
        let ready = match track.audio.clone().prepare(&player.effects).await {
            Ok(ready) => ready,
            Err(e) => return self.say(ctx, e).await.map(|()| false),
        };
        let call = match self.join(ctx).await {
            Ok(call) => call,
            Err(e) => return self.say(ctx, e).await.map(|()| false),
        };
        let title = track.title.clone();
        let position = {
            let mut guard = call.lock().await;
            let waiting = guard.queue().len();
            (waiting < MAX_QUEUE).then(|| {
                player.announce_in(self.channel_id, waiting == 0);
                let user = Some(self.user);
                let current = guard.queue().current();
                let position = player::add(ctx, &call, &mut guard, &player, track, ready, user);
                match current.filter(|t| player.is_filler(&t.data::<Item>())) {
                    Some(radio) => {
                        let _ = radio.stop();
                        position - 1
                    }
                    None => position,
                }
            })
        };
        let text = match position {
            None => say!(
                "Die Warteschlange ist voll (höchstens {MAX_QUEUE} Titel)."
                    | "The queue is full (at most {MAX_QUEUE} titles)."
            ),
            Some(0 | 1) => say!("▶️ Spiele {title}{note}" | "▶️ Playing {title}{note}"),
            Some(n) => say!(
                "➕ {title} – Platz {}{note}" | "➕ {title} – position {}{note}",
                n - 1
            ),
        };
        self.say(ctx, text).await?;
        Ok(position.is_some())
    }
}

async fn seek(
    track: &songbird::tracks::TrackHandle,
    item: &Item,
    text: &str,
) -> Result<String, String> {
    let Some(length) = item.length else {
        return Err(tr("In einem Livestream kannst du nicht spulen.").into());
    };
    let Some(to) = target(text, item.position()) else {
        return Err(tr("Schreib die Stelle als `1:30`, `90`, `+30` oder `-15`.").into());
    };
    if to >= length {
        return Err(say!(
            "Der Titel ist nur {} lang." | "The title is only {} long.",
            clock(length)
        ));
    }
    let done = track.seek(to).result_async();
    match tokio::time::timeout(Duration::from_secs(10), done).await {
        Ok(Ok(_)) => Ok(say!(
            "⏩ Weiter bei {} von {}." | "⏩ Continuing at {} of {}.",
            clock(to),
            clock(length)
        )),
        _ => Err(tr("Diese Stelle ist gerade nicht erreichbar.").into()),
    }
}

struct Failed {
    text: String,
    /// Titel, zu dem das Mitglied eine eigene Datei beisteuern kann.
    item: Option<library::Item>,
}

impl From<String> for Failed {
    fn from(text: String) -> Self {
        Self { text, item: None }
    }
}

/// Lädt den nächsten Titel, gleich ob Link, Suche, Datei der Bibliothek oder Liste.
async fn load(
    client: &Client,
    owner: Owner,
    scope: &str,
    entries: &mut VecDeque<Entry>,
) -> Result<Titled, Failed> {
    let first = entries.front().cloned();
    let Some(first) = first.filter(|e| e.item.is_none()) else {
        return Ok(sources::next(client, owner, entries).await?);
    };
    if let Some(key) = first.link.strip_prefix("local://") {
        entries.pop_front();
        return Ok(search::resolve(owner, key, scope).await?);
    }
    if let Some(url) = parse_url(&first.link) {
        match library::identify(&url) {
            Err(reason) if !library::is_youtube(&url) => {
                entries.pop_front();
                return Err(reason.to_owned().into());
            }
            Ok(Some(item)) => {
                entries.pop_front();
                let found = item.resolve(client, owner, scope).await;
                return found.map_err(|text| Failed {
                    text,
                    item: Some(item),
                });
            }
            _ => {}
        }
    }
    Ok(sources::next(client, owner, entries).await?)
}

/// Dateiname oder Host, ohne Query (kann Zugangsdaten enthalten) und Markdown.
fn title(url: &Url) -> String {
    let name = url
        .path_segments()
        .and_then(|mut s| s.next_back())
        .filter(|s| !s.is_empty())
        .or_else(|| url.host_str())
        .unwrap_or(tr("Titel"));
    format!("`{}`", shorten(&name.replace('`', ""), 60))
}

// --- Schutz vor SSRF: Servermitglieder duerfen keine internen Adressen abrufen. ---

pub(super) fn parse_url(raw: &str) -> Option<Url> {
    Url::parse(raw.trim()).ok().filter(url_allowed)
}

/// Hostnamen prueft zusaetzlich `PublicDns` nach der Aufloesung.
fn url_allowed(url: &Url) -> bool {
    if !matches!(url.scheme(), "http" | "https") {
        return false;
    }
    let Some(host) = url.host_str() else {
        return false;
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    host.parse::<IpAddr>().map_or(true, is_public)
}

fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => {
            let s = v6.segments();
            // Nur globales Unicast (2000::/3), ohne Doku-, Teredo- und 6to4-Netze,
            // die eingebettete IPv4-Adressen transportieren koennen.
            (s[0] & 0xe000) == 0x2000
                && s[0] != 0x2002
                && !(s[0] == 0x2001 && (s[1] < 0x0200 || s[1] == 0x0db8))
        }
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_documentation()
        || a == 0
        || a >= 224
        || (a == 100 && (64..128).contains(&b))
        || (a == 192 && b == 0 && c == 0)
        || (a == 198 && (18..20).contains(&b)))
}

struct PublicDns;

impl Resolve for PublicDns {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let addrs: Vec<SocketAddr> = tokio::net::lookup_host((name.as_str(), 0))
                .await?
                .filter(|a| is_public(a.ip()))
                .collect();
            if addrs.is_empty() {
                return Err(tr("Adresse nicht erlaubt").into());
            }
            Ok(Box::new(addrs.into_iter()) as Addrs)
        })
    }
}

/// Je Titel ein eigener Client: Verbindungen haengen an der Runtime des Bots,
/// ein globaler Pool wuerde sie ueber deren Ende hinaus behalten.
pub(super) fn client() -> reqwest::Result<Client> {
    Client::builder()
        .dns_resolver(Arc::new(PublicDns))
        // Ein Proxy wuerde die Namensaufloesung uebernehmen und die Pruefung umgehen.
        .no_proxy()
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(30))
        .redirect(redirect::Policy::custom(|attempt| {
            if attempt.previous().len() > 5 || !url_allowed(attempt.url()) {
                attempt.stop()
            } else {
                attempt.follow()
            }
        }))
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn votes_need_more_than_half() {
        for (listeners, needed) in [(1, 1), (2, 2), (3, 2), (4, 3), (5, 3)] {
            assert_eq!(majority(listeners), needed);
        }
    }

    #[test]
    fn songs_are_searched_without_video_noise() {
        assert_eq!(song("A - B (Official Video) [4K]"), "A - B");
        assert_eq!(song("(Intro)"), "(Intro)");
        assert_eq!(song("a) b"), "a b");
    }

    #[test]
    fn an_older_form_does_not_wipe_the_rights() {
        let read = serde_json::from_value::<Form>;
        let new = serde_json::json!({"djs": [], "rights": {}, "standard": null,
            "autoplay": false, "home": null, "link": ""});
        assert!(read(new.clone()).is_ok());
        for field in ["djs", "rights", "standard"] {
            let mut old = new.clone();
            old.as_object_mut().unwrap().remove(field);
            assert!(read(old).is_err(), "{field}");
        }
    }

    #[test]
    fn internal_urls_are_rejected() {
        for bad in [
            "http://127.0.0.1:9090/api/bots",
            "http://2130706433/",
            "http://[::1]/",
            "http://[::ffff:10.0.0.1]/a.mp3",
            "http://169.254.169.254/latest",
            "http://192.168.1.1/a.mp3",
            "file:///etc/passwd",
            "ftp://example.com/a.mp3",
            "kein link",
        ] {
            assert!(parse_url(bad).is_none(), "{bad}");
        }
        assert!(parse_url("https://example.com/a.mp3?x=1").is_some());
        assert!(parse_url("http://1.1.1.1/a.mp3").is_some());
    }

    #[tokio::test]
    async fn names_resolving_to_loopback_are_rejected() {
        let err = client()
            .unwrap()
            .get("http://localhost:9/")
            .send()
            .await
            .unwrap_err();
        assert!(
            format!("{err:?}").contains("Adresse nicht erlaubt"),
            "{err:?}"
        );
    }

    /// Prueft, dass die Decoder tatsaechlich in songbird ankommen.
    #[tokio::test]
    async fn wav_input_is_playable() {
        let samples = vec![0u8; 48_000 * 4 / 10];
        let mut wav = Vec::new();
        wav.extend(b"RIFF");
        wav.extend((36 + samples.len() as u32).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16u32.to_le_bytes());
        wav.extend(1u16.to_le_bytes());
        wav.extend(2u16.to_le_bytes());
        wav.extend(48_000u32.to_le_bytes());
        wav.extend(192_000u32.to_le_bytes());
        wav.extend(4u16.to_le_bytes());
        wav.extend(16u16.to_le_bytes());
        wav.extend(b"data");
        wav.extend((samples.len() as u32).to_le_bytes());
        wav.extend(samples);
        let input = songbird::input::Input::from(wav)
            .make_playable_async(
                songbird::input::codecs::get_codec_registry(),
                songbird::input::codecs::get_probe(),
            )
            .await
            .unwrap();
        assert!(input.is_playable());
    }

    #[tokio::test]
    #[ignore = "braucht Internet"]
    async fn https_download_works() {
        let r = client().unwrap().get("https://example.com/").send().await;
        assert!(r.unwrap().status().is_success());
    }

    /// Der Voice-Gateway von songbird braucht einen eindeutigen TLS-Provider.
    #[test]
    #[allow(deprecated)]
    fn voice_tls_provider_is_unambiguous() {
        let _ = rustls::ClientConfig::builder();
    }
    #[test]
    fn title_hides_query() {
        let url = parse_url("https://example.com/m/song.mp3?token=geheim").unwrap();
        assert_eq!(title(&url), "`song.mp3`");
    }
}
