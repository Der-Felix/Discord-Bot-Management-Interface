//! Eigene Sprachkanäle auf Zeit, Vorlesen von Nachrichten und Aufnahmen.

use crate::discord::{speak, speak_in, spoken, tr};
use std::{collections::BTreeMap, path::PathBuf, process::Stdio, sync::Arc, time::Duration};

use serde::{Deserialize, Serialize};
use serenity::all::{
    ChannelId, ChannelType, CommandInteraction, CommandOptionType, Context, CreateChannel,
    CreateCommand, CreateCommandOption, EditChannel, GuildId, Http, Message, PermissionOverwrite,
    PermissionOverwriteType, Permissions, RoleId, UserId, VoiceState,
};
use songbird::tracks::Track;
use tokio::{fs, io::AsyncWriteExt, process::Command};

use super::{
    describe, finish, int_arg,
    kit::{
        allowed, bool_arg, channel, channel_arg, choices, number, plain, text, user, user_arg,
        Guilds,
    },
    manage::group,
    music::{connect, listeners},
    option, recording, reply,
    settings::Places,
    shorten, slash, str_arg, sub_args, subcommand, Store,
};
use crate::manager::{lock, Bot};

pub const MAX_SPEECH: usize = 300;
/// So viele Nachrichten warten höchstens aufs Vorlesen.
const MAX_WAITING: usize = 5;
const MAX_ROOMS: usize = 50;
pub(super) const LANGUAGES: [(&str, &str); 6] = [
    ("Deutsch", "de-DE"),
    ("Englisch", "en-US"),
    ("Französisch", "fr-FR"),
    ("Spanisch", "es-ES"),
    ("Italienisch", "it-IT"),
    ("Türkisch", "tr-TR"),
];

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Rooms {
    /// Wer diesen Kanal betritt, bekommt einen eigenen.
    hub: Option<ChannelId>,
    rooms: BTreeMap<ChannelId, UserId>,
    /// Aus diesem Kanal wird vorgelesen.
    read: Option<ChannelId>,
    language: String,
}

pub type Data = Guilds<Rooms>;

#[derive(Serialize, Deserialize)]
pub struct Form {
    rooms: bool,
    /// Gilt, wenn der Kanal zum Öffnen beim Speichern neu entsteht.
    category: Option<ChannelId>,
    read: Option<ChannelId>,
    language: String,
}

pub fn form(store: &Store, guild: GuildId) -> Form {
    let r = store.rooms.get(guild);
    Form {
        rooms: r.hub.is_some(),
        category: None,
        read: r.read,
        language: match r.language.is_empty() {
            true => LANGUAGES[0].1.into(),
            false => r.language,
        },
    }
}

pub async fn apply(
    store: &Store,
    http: &Http,
    guild: GuildId,
    form: Form,
    places: &Places,
) -> Result<(), String> {
    places.category(form.category)?;
    places.channel(form.read)?;
    if !LANGUAGES.iter().any(|(_, key)| *key == form.language) {
        return Err(tr("Diese Sprache gibt es nicht.").into());
    }
    let old = store.rooms.get(guild).hub;
    let hub = match (form.rooms, old) {
        (true, Some(old)) if places.voice(Some(old)).is_ok() => Some(old),
        (true, _) => Some(speak(store, Some(guild), open_hub(http, guild, form.category)).await?),
        (false, old) => {
            if let Some(old) = old.filter(|old| places.voice(Some(*old)).is_ok()) {
                old.delete(http).await.map_err(|e| describe(&e))?;
            }
            None
        }
    };
    store.rooms.with(guild, |r| {
        r.hub = hub;
        r.read = form.read;
        r.language = form.language;
    });
    Ok(())
}

/// Legt den Kanal an, der eigene Räume öffnet.
async fn open_hub(
    http: &Http,
    guild: GuildId,
    category: Option<ChannelId>,
) -> Result<ChannelId, String> {
    let mut new = CreateChannel::new(tr("➕ Raum öffnen")).kind(ChannelType::Voice);
    if let Some(category) = category {
        new = new.category(category);
    }
    let made = guild.create_channel(http, new).await;
    made.map(|c| c.id).map_err(|e| describe(&e))
}

/// Reihenfolge beim Vorlesen, je Server.
#[derive(Default)]
pub struct Speakers(
    std::sync::Mutex<std::collections::HashMap<GuildId, Arc<tokio::sync::Mutex<()>>>>,
);

impl Speakers {
    /// `None`, wenn schon zu viele warten.
    fn turn(&self, guild: GuildId) -> Option<Arc<tokio::sync::Mutex<()>>> {
        let turn = lock(&self.0).entry(guild).or_default().clone();
        // Einer steht in der Liste, einer ist dieser hier.
        (Arc::strong_count(&turn) <= MAX_WAITING + 2).then_some(turn)
    }
}

pub fn definitions() -> Vec<CreateCommand> {
    vec![
        slash("room", "Eigene Sprachkanäle auf Zeit")
            .add_option(
                subcommand("name", "Benennt deinen Raum um").add_sub_option(text(
                    "name",
                    "Neuer Name",
                    80,
                )),
            )
            .add_option(
                subcommand("limit", "Begrenzt deinen Raum").add_sub_option(number(
                    "anzahl",
                    "0 = unbegrenzt",
                    0,
                    99,
                )),
            )
            .add_option(subcommand("lock", "Niemand Neues darf rein"))
            .add_option(subcommand("unlock", "Alle dürfen wieder rein"))
            .add_option(
                subcommand("allow", "Lässt jemanden trotz Sperre rein").add_sub_option(user("Wen")),
            )
            .add_option(
                subcommand("kick", "Wirft jemanden aus deinem Raum").add_sub_option(user("Wen")),
            ),
        slash("tts", "Liest Text im Sprachkanal vor").add_option(
            subcommand("say", "Liest einen Text vor").add_sub_option(text(
                "text",
                "Was",
                MAX_SPEECH as u16,
            )),
        ),
        slash("record", "Nimmt den Sprachkanal auf, nur mit Zustimmung")
            .add_option(subcommand(
                "start",
                "Startet die Aufnahme (Mitglieder verschieben)",
            ))
            .add_option(
                subcommand("stop", "Beendet sie und sendet die Datei").add_sub_option(
                    option(
                        CommandOptionType::Boolean,
                        "verwerfen",
                        "Aufnahme löschen statt senden",
                    )
                    .required(false),
                ),
            ),
    ]
}

pub fn manage() -> Vec<CreateCommandOption> {
    vec![
        group("room", "Eigene Räume")
            .add_sub_option(subcommand(
                "setup",
                "Legt den Kanal an, der eigene Räume öffnet",
            ))
            .add_sub_option(subcommand("off", "Schaltet die Räume ab")),
        group("tts", "Vorlesen")
            .add_sub_option(
                subcommand("channel", "Liest alle Nachrichten eines Kanals vor")
                    .add_sub_option(channel("Leer lassen zum Abschalten").required(false)),
            )
            .add_sub_option(
                subcommand("language", "Sprache der Stimme").add_sub_option(choices(
                    text(
                        "sprache",
                        "Muss dort installiert sein, wo der Bot läuft",
                        10,
                    ),
                    &LANGUAGES,
                )),
            ),
    ]
}

pub async fn command(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    let (sub, options) = sub_args(cmd.data.options());
    match (cmd.data.name.as_str(), sub) {
        ("room", _) => room(ctx, bot, cmd, guild).await,
        ("record", "start") => recording::start(ctx, bot, cmd, guild).await,
        ("record", _) => {
            let discard = bool_arg(&options, "verwerfen").unwrap_or(false);
            recording::stop(ctx, bot, cmd, guild, discard).await
        }
        (_, "say") => {
            let Some(channel) = here(ctx, guild, cmd.user.id) else {
                return reply(ctx, cmd, tr("Du musst in einem Sprachkanal sein."), true).await;
            };
            cmd.defer_ephemeral(ctx).await?;
            let text = match read_aloud(ctx, bot, guild, channel, str_arg(&options, "text")).await {
                Ok(()) => tr("🔊 Vorgelesen.").into(),
                Err(e) => e,
            };
            finish(ctx, cmd, text).await
        }
        _ if !allowed(cmd, Permissions::MANAGE_GUILD) => {
            reply(ctx, cmd, tr("Dafür brauchst du „Server verwalten“."), true).await
        }
        (_, "channel") => {
            let target = channel_arg(&options, "kanal").map(|c| c.id);
            bot.store().rooms.with(guild, |r| r.read = target);
            let text = match target {
                Some(c) => say!("Ich lese vor, was in <#{c}> steht, sobald die schreibende Person in einem Sprachkanal ist." | "I read aloud what is written in <#{c}> while the writer is in a voice channel."),
                None => tr("Vorlesen ist abgeschaltet.").into(),
            };
            reply(ctx, cmd, text, true).await
        }
        _ => {
            let language = str_arg(&options, "sprache").to_owned();
            bot.store().rooms.with(guild, |r| r.language = language);
            let text = tr("Gespeichert. Fehlt die Stimme auf dem Rechner des Bots, spricht die Standardstimme.");
            reply(ctx, cmd, text, true).await
        }
    }
}

pub fn here(ctx: &Context, guild: GuildId, user: UserId) -> Option<ChannelId> {
    ctx.cache.guild(guild)?.voice_states.get(&user)?.channel_id
}

async fn room(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    let store = bot.store();
    let (sub, options) = sub_args(cmd.data.options());
    if matches!(sub, "setup" | "off") {
        if !allowed(cmd, Permissions::MANAGE_CHANNELS) {
            return reply(ctx, cmd, tr("Dafür brauchst du „Kanäle verwalten“."), true).await;
        }
        cmd.defer_ephemeral(ctx).await?;
        if sub == "off" {
            // Offene Räume bleiben, bis sie leer sind.
            let old = store.rooms.with(guild, |r| r.hub.take());
            if let Some(old) = old {
                crate::journal::tell("voice", "Alten Startkanal löschen", old.delete(ctx).await);
            }
            return finish(ctx, cmd, tr("Räume sind abgeschaltet.")).await;
        }
        if store.rooms.get(guild).hub.is_some() {
            return finish(
                ctx,
                cmd,
                tr("Es gibt schon einen Kanal dafür. Mit `/manage room off` entfernst du ihn."),
            )
            .await;
        }
        let category = ctx.cache.guild(guild).and_then(|g| {
            let c = g.channels.get(&cmd.channel_id)?;
            c.parent_id
        });
        let text = match open_hub(&ctx.http, guild, category).await {
            Ok(id) => {
                store.rooms.with(guild, |r| r.hub = Some(id));
                say!("Fertig: Wer <#{id}> betritt, bekommt einen eigenen Raum. Er verschwindet, wenn er leer ist." | "Done: anyone who enters <#{id}> gets a room of their own. It disappears when it is empty.")
            }
            Err(text) => text,
        };
        return finish(ctx, cmd, text).await;
    }
    let channel = here(ctx, guild, cmd.user.id);
    let owner = channel.and_then(|c| store.rooms.get(guild).rooms.get(&c).copied());
    let manages = owner == Some(cmd.user.id) || allowed(cmd, Permissions::MANAGE_CHANNELS);
    let Some(channel) = channel.filter(|_| owner.is_some() && manages) else {
        return reply(ctx, cmd, tr("Das geht nur in deinem eigenen Raum."), true).await;
    };
    cmd.defer_ephemeral(ctx).await?;
    let everyone = PermissionOverwriteType::Role(RoleId::new(guild.get()));
    let target = user_arg(&options, "mitglied").map(|u| u.id);
    let done = match (sub, target) {
        ("name", _) => {
            let edit = EditChannel::new().name(str_arg(&options, "name"));
            channel.edit(ctx, edit).await.map(drop)
        }
        ("limit", _) => {
            let limit = int_arg(&options, "anzahl").unwrap_or(0) as u32;
            channel
                .edit(ctx, EditChannel::new().user_limit(limit))
                .await
                .map(drop)
        }
        ("lock" | "unlock", _) => {
            // Rechte der Vorlage behalten, nur das Beitreten umschalten.
            let old = ctx.cache.guild(guild).and_then(|g| {
                let all = &g.channels.get(&channel)?.permission_overwrites;
                all.iter().find(|o| o.kind == everyone).cloned()
            });
            let (allow, deny) = old.map_or(Default::default(), |o| (o.allow, o.deny));
            let connect = Permissions::CONNECT;
            let rule = PermissionOverwrite {
                allow: allow - connect,
                deny: if sub == "lock" {
                    deny | connect
                } else {
                    deny - connect
                },
                kind: everyone,
            };
            channel.create_permission(ctx, rule).await
        }
        ("allow", Some(user)) => {
            let rule = PermissionOverwrite {
                allow: Permissions::CONNECT | Permissions::VIEW_CHANNEL,
                deny: Permissions::empty(),
                kind: PermissionOverwriteType::Member(user),
            };
            channel.create_permission(ctx, rule).await
        }
        (_, Some(user)) if here(ctx, guild, user) == Some(channel) => {
            guild.disconnect_member(ctx, user).await.map(drop)
        }
        _ => return finish(ctx, cmd, tr("Dieses Mitglied ist nicht in deinem Raum.")).await,
    };
    let text = match done {
        Ok(()) => tr("Erledigt.").into(),
        Err(e) => describe(&e),
    };
    finish(ctx, cmd, text).await
}

pub async fn on_voice(ctx: &Context, bot: &Bot, old: Option<&VoiceState>, new: &VoiceState) {
    let Some(guild) = new.guild_id else {
        return;
    };
    let before = old.and_then(|o| o.channel_id);
    if before == new.channel_id {
        return;
    }
    if let Some(before) = before {
        clean(ctx, bot, guild, before).await;
    }
    let store = bot.store();
    let rooms = store.rooms.get(guild);
    if rooms.hub.is_none() || rooms.hub != new.channel_id || rooms.rooms.len() >= MAX_ROOMS {
        return;
    }
    let owner = new.user_id;
    let name = new.member.as_ref().map(|m| m.display_name().to_owned());
    let name = plain(&name.unwrap_or_else(|| tr("Neuer Raum").into()), 60);
    let category = ctx
        .cache
        .guild(guild)
        .and_then(|g| g.channels.get(&rooms.hub?)?.parent_id);
    let access = PermissionOverwrite {
        allow: Permissions::CONNECT | Permissions::VIEW_CHANNEL | Permissions::SPEAK,
        deny: Permissions::empty(),
        kind: PermissionOverwriteType::Member(owner),
    };
    let mut room = CreateChannel::new(format!("🔊 {name}"))
        .kind(ChannelType::Voice)
        .permissions([access]);
    if let Some(category) = category {
        room = room.category(category);
    }
    let room = match guild.create_channel(ctx, room).await {
        Ok(c) => c.id,
        Err(e) => return tracing::warn!(bot = %bot.id, "Eigener Raum: {}", describe(&e)),
    };
    store.rooms.with(guild, |r| r.rooms.insert(room, owner));
    if guild.move_member(ctx, owner, room).await.is_err() {
        // Schon wieder gegangen oder kein Recht zum Verschieben.
        remove(ctx, bot, guild, room).await;
    }
}

async fn remove(ctx: &Context, bot: &Bot, guild: GuildId, room: ChannelId) {
    bot.store().rooms.with(guild, |r| r.rooms.remove(&room));
    crate::journal::tell("voice", "Eigenen Raum löschen", room.delete(ctx).await);
}

/// Löscht einen eigenen Raum, sobald er leer ist.
async fn clean(ctx: &Context, bot: &Bot, guild: GuildId, room: ChannelId) {
    if bot.store().rooms.get(guild).rooms.contains_key(&room)
        && listeners(&ctx.cache, guild, room).is_empty()
    {
        remove(ctx, bot, guild, room).await;
    }
}

/// Räumt auf, was während einer Pause des Bots leer wurde.
pub async fn on_minute(ctx: &Context, bot: &Bot) {
    let store = bot.store();
    for guild in store.rooms.ids() {
        // Ohne Serverdaten sähe jeder Raum leer aus.
        if ctx.cache.guild(guild).is_none() {
            continue;
        }
        for room in store.rooms.get(guild).rooms.into_keys() {
            clean(ctx, bot, guild, room).await;
        }
    }
}

pub fn on_channel_delete(bot: &Bot, guild: GuildId, channel: ChannelId) {
    bot.store().rooms.with(guild, |r| {
        r.rooms.remove(&channel);
        r.hub = r.hub.filter(|c| *c != channel);
        r.read = r.read.filter(|c| *c != channel);
    });
}

pub async fn on_message(ctx: &Context, bot: &Arc<Bot>, guild: GuildId, m: &Message) {
    if bot.store().rooms.get(guild).read != Some(m.channel_id) {
        return;
    }
    let Some(channel) = here(ctx, guild, m.author.id) else {
        return;
    };
    let text = m.content_safe(&ctx.cache);
    let (ctx, bot) = (ctx.clone(), bot.clone());
    // Das Vorlesen dauert, andere Module sollen nicht warten.
    let task = async move {
        if let Err(e) = read_aloud(&ctx, &bot, guild, channel, &text).await {
            tracing::debug!(bot = %bot.id, "Vorlesen: {e}");
        }
    };
    tokio::spawn(speak_in(spoken(), task));
}

/// Text so, wie man ihn spricht: ohne Links, Emoji-Kennungen und Formatierung.
fn speakable(text: &str) -> String {
    let words = text.split_whitespace().map(|word| {
        if word.contains("://") {
            return tr("Link").to_owned();
        }
        // `<:name:123>` und `<a:name:123>`
        let emoji = word.strip_prefix('<').and_then(|w| w.strip_suffix('>'));
        match emoji.and_then(|w| w.split(':').nth(1)) {
            Some(name) => name.to_owned(),
            None => word.replace(['*', '`', '|', '~', '_', '#', '@', '\u{200b}'], ""),
        }
    });
    shorten(words.collect::<Vec<_>>().join(" ").trim(), MAX_SPEECH)
}

struct Spoken(PathBuf);

impl Drop for Spoken {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Der Text geht über die Standardeingabe, er wird nie Teil eines Befehls.
const SCRIPT: &str = "[Console]::InputEncoding=[Text.Encoding]::UTF8;\
Add-Type -AssemblyName System.Speech;\
$s=New-Object System.Speech.Synthesis.SpeechSynthesizer;\
try{$s.SelectVoiceByHints('NotSet','NotSet',0,[Globalization.CultureInfo]$env:DISCORD_BMI_LANG)}catch{};\
$s.SetOutputToWaveFile($env:DISCORD_BMI_OUT);\
$s.Speak([Console]::In.ReadToEnd());\
$s.Dispose()";

/// Stimmen, die macOS mitbringt.
fn mac_voice(language: &str) -> &'static str {
    match language {
        "en-US" => "Samantha",
        "fr-FR" => "Thomas",
        "es-ES" => "Mónica",
        "it-IT" => "Alice",
        "tr-TR" => "Yelda",
        _ => "Anna",
    }
}

async fn synthesize(text: &str, language: &str) -> Result<Spoken, String> {
    let error = tr("Die Sprachausgabe ist auf dem Rechner des Bots nicht verfügbar.");
    let file =
        Spoken(std::env::temp_dir().join(format!("discord-bmi-{}.wav", uuid::Uuid::new_v4())));
    let mut cmd = if cfg!(windows) {
        let mut cmd = Command::new("powershell.exe");
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
            .env("DISCORD_BMI_LANG", language)
            .env("DISCORD_BMI_OUT", &file.0);
        cmd
    } else if cfg!(target_os = "macos") {
        let mut cmd = Command::new("/usr/bin/say");
        cmd.args(["-v", mac_voice(language), "--file-format=WAVE"])
            .args(["--data-format=LEI16@22050", "-f", "-", "-o"])
            .arg(&file.0);
        cmd
    } else {
        let mut cmd = Command::new("espeak-ng");
        let voice = language.split('-').next().unwrap_or("de");
        cmd.args(["--stdin", "-v", voice, "-w"]).arg(&file.0);
        cmd
    };
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| error)?;
    let run = async {
        let mut stdin = child.stdin.take()?;
        stdin.write_all(text.as_bytes()).await.ok()?;
        drop(stdin);
        child.wait().await.ok().filter(|s| s.success())
    };
    let done = tokio::time::timeout(Duration::from_secs(30), run).await;
    done.ok().flatten().ok_or(error)?;
    Ok(file)
}

/// Spieldauer einer WAV-Datei aus ihrem Kopf.
fn duration(wav: &[u8]) -> Option<Duration> {
    let rate = u32::from_le_bytes(wav.get(28..32)?.try_into().ok()?);
    (wav.starts_with(b"RIFF") && rate > 0)
        .then(|| Duration::from_secs_f64((wav.len() - 44.min(wav.len())) as f64 / f64::from(rate)))
}

pub async fn read_aloud(
    ctx: &Context,
    bot: &Bot,
    guild: GuildId,
    channel: ChannelId,
    text: &str,
) -> Result<(), String> {
    let text = speakable(text);
    if !text.chars().any(char::is_alphanumeric) {
        return Err(tr("Darin gibt es nichts vorzulesen.").into());
    }
    let store = bot.store();
    let turn = store.speakers.turn(guild);
    let turn = turn.ok_or(tr("Es warten schon zu viele Texte."))?;
    let _turn = turn.lock().await;
    let language = match store.rooms.get(guild).language {
        l if l.is_empty() => "de-DE".to_owned(),
        l => l,
    };
    let file = synthesize(&text, &language).await?;
    let data = fs::read(&file.0).await.map_err(|e| e.to_string())?;
    let length = duration(&data).ok_or(tr("Die Sprachausgabe war leer."))?;
    let call = connect(ctx, bot, guild, channel, false).await?;
    call.lock().await.play(Track::new(data.into()));
    tokio::time::sleep(length + Duration::from_millis(300)).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speech_leaves_out_markup() {
        let text = "**Hallo** <a:winken:123> schau https://example.com/x?y=z `an`";
        assert_eq!(speakable(text), "Hallo winken schau Link an");
        assert_eq!(speakable(&"a ".repeat(500)).chars().count(), MAX_SPEECH);
        assert!(!speakable("*** <> ~~").chars().any(char::is_alphanumeric));
    }

    #[test]
    fn only_a_few_texts_wait() {
        let s = Speakers::default();
        let guild = GuildId::new(1);
        let all: Vec<_> = (0..20).filter_map(|_| s.turn(guild)).collect();
        assert_eq!(all.len(), MAX_WAITING + 1);
        drop(all);
        assert!(s.turn(guild).is_some());
    }

    #[tokio::test]
    #[ignore = "braucht die Sprachausgabe von Windows oder macOS oder espeak-ng"]
    async fn text_becomes_speech() {
        // Anführungszeichen und Befehle bleiben Text.
        let file = synthesize("Hallo \"Welt\"; $(exit 3) 'äöü'", "de-DE")
            .await
            .unwrap();
        let data = std::fs::read(&file.0).unwrap();
        let length = duration(&data).unwrap();
        assert!((1..30).contains(&length.as_secs()), "{length:?}");
        let path = file.0.clone();
        drop(file);
        assert!(!path.exists());
    }
}
