//! Soundboard: kurze Clips je Server, jeder mit eigenem Slash-Befehl.
//!
//! Die Clips liegen als `NAME.ogg` im Musikordner und überstehen einen Neustart.
use super::{
    audio::Audio,
    cookies::Owner,
    library,
    player::{connect, LeaveAfter},
    search, sources, upload, Request,
};
use crate::discord::{localized, tr};
use crate::{
    discord::{int_arg, manage::group, option, reserved, slash, str_arg, sub_args, subcommand},
    manager::{lock, Bot},
};
use serenity::all::{
    ButtonStyle, ChannelId, CommandInteraction, CommandOptionType, Context, CreateActionRow,
    CreateButton, CreateCommand, CreateCommandOption, GuildId, Http, Permissions, ResolvedValue,
    UserId,
};
use songbird::{tracks::Track, Event, TrackEvent};
use std::path::{Path, PathBuf};
use tokio::fs;

/// So viele eigene Befehle erlaubt Discord je Server.
const MAX_SOUNDS: usize = 100;
const MAX_SECONDS: i64 = 60;
/// Fünf Reihen mit fünf Schaltflächen passen in eine Nachricht.
const MAX_BUTTONS: usize = 25;

pub(super) fn definition() -> CreateCommand {
    let name = |text| {
        option(CommandOptionType::String, "name", text)
            .min_length(1)
            .max_length(32)
    };
    slash("sound", "Soundboard: Sounds abspielen")
        .add_option(
            subcommand("play", "Spielt einen Sound, auch während Musik läuft")
                .add_sub_option(name("Name des Sounds").set_autocomplete(true)),
        )
        .add_option(subcommand("list", "Zeigt alle Sounds als Schaltflächen"))
        .add_option(
            subcommand(
                "intro",
                "Sound, wenn ein Mitglied einen Sprachkanal betritt",
            )
            .add_sub_option(
                name("Name des Sounds, leer lassen zum Abschalten")
                    .required(false)
                    .set_autocomplete(true),
            )
            .add_sub_option(
                option(CommandOptionType::User, "mitglied", "Standard: du selbst").required(false),
            ),
        )
}

pub(super) fn manage() -> CreateCommandOption {
    let name = |text| {
        option(CommandOptionType::String, "name", text)
            .min_length(1)
            .max_length(32)
    };
    let seconds = |id, text, least| {
        option(CommandOptionType::Integer, id, text)
            .required(false)
            .min_int_value(least)
    };
    group("sound", "Soundboard")
        .add_sub_option(
            subcommand("add", "Legt einen Sound mit eigenem Befehl an")
                .add_sub_option(name("Name des Befehls, z. B. airhorn für /airhorn"))
                .add_sub_option(
                    option(
                        CommandOptionType::Attachment,
                        "datei",
                        "Audio- oder Videodatei, maximal 25 MiB",
                    )
                    .required(false),
                )
                .add_sub_option(
                    option(
                        CommandOptionType::String,
                        "link",
                        "Oder ein Link, z. B. YouTube",
                    )
                    .required(false)
                    .max_length(1000),
                )
                .add_sub_option(seconds("start", "Ab welcher Sekunde (Standard: 0)", 0))
                .add_sub_option(
                    seconds(
                        "dauer",
                        "Länge in Sekunden (Standard und Höchstwert: 60)",
                        1,
                    )
                    .max_int_value(MAX_SECONDS as u64),
                ),
        )
        .add_sub_option(
            subcommand("remove", "Löscht einen Sound und seinen Befehl")
                .add_sub_option(name("Name des Sounds").set_autocomplete(true)),
        )
}

/// Erlaubt, was Discord als Befehlsnamen annimmt und kein eingebauter Befehl ist.
fn valid(name: &str) -> bool {
    (1..=32).contains(&name.chars().count())
        && name
            .chars()
            .all(|c| matches!(c, 'a'..='z' | '0'..='9' | '_' | '-' | 'ä' | 'ö' | 'ü' | 'ß'))
}

fn folder(root: &Path, bot: UserId, guild: GuildId) -> PathBuf {
    root.join(format!(".sounds-{bot}-{guild}"))
}

/// Der Vorsatz hält unter Windows reservierte Namen wie `con` fern.
fn file(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("sound-{name}.ogg"))
}

/// Löscht alle Sounds eines Servers.
pub(super) async fn forget_files(bot: UserId, guild: GuildId) {
    let _ = fs::remove_dir_all(folder(&library::root(), bot, guild)).await;
}

async fn names(dir: &Path) -> Vec<String> {
    let mut found = vec![];
    if let Ok(mut entries) = fs::read_dir(dir).await {
        while let Ok(Some(entry)) = entries.next_entry().await {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let name = name
                .strip_prefix("sound-")
                .and_then(|n| n.strip_suffix(".ogg"));
            if let Some(name) = name.filter(|n| valid(n)) {
                found.push(name.to_owned());
            }
        }
    }
    found.sort();
    found
}

fn own_command(name: &str) -> CreateCommand {
    slash(name, "Eigener Sound vom Soundboard")
}

/// Gleicht die eigenen Befehle eines Servers mit den gespeicherten Sounds ab.
///
/// `custom` sind die übrigen eigenen Befehle, Discord ersetzt immer alle zusammen.
pub(crate) async fn sync(
    http: &Http,
    bot: UserId,
    guild: GuildId,
    enabled: bool,
    custom: Option<Vec<CreateCommand>>,
) {
    let dir = folder(&library::root(), bot, guild);
    if !dir.is_dir() && custom.is_none() {
        return;
    }
    let mut commands = custom.unwrap_or_default();
    if enabled {
        commands.extend(names(&dir).await.iter().map(|n| own_command(n)));
    }
    commands.truncate(MAX_SOUNDS);
    let done = http
        .create_guild_commands(guild, &localized(&commands))
        .await;
    crate::journal::tell("custom", "Eigene Befehle und Sounds anmelden", done);
}

pub(crate) async fn names_for(bot: UserId, guild: GuildId) -> Vec<String> {
    names(&folder(&library::root(), bot, guild)).await
}

/// Speichert eine Datei aus der Weboberfläche als Sound.
pub(crate) async fn add_file(
    bot: UserId,
    guild: GuildId,
    name: &str,
    data: &[u8],
) -> Result<(), String> {
    let dir = folder(&library::root(), bot, guild);
    save(&dir, name, Source::Data(data), (0, MAX_SECONDS as u32)).await
}

pub(crate) async fn delete(bot: UserId, guild: GuildId, name: &str) -> bool {
    let dir = folder(&library::root(), bot, guild);
    valid(name) && fs::remove_file(file(&dir, name)).await.is_ok()
}

/// Spielt den Sound eines Mitglieds, das einen Kanal betritt. War der Bot nicht da,
/// geht er danach wieder.
pub(super) async fn intro(
    ctx: &Context,
    bot: &Bot,
    guild: GuildId,
    channel: ChannelId,
    name: &str,
) {
    let user = ctx.cache.current_user().id;
    let path = file(&folder(&library::root(), user, guild), name);
    let player = bot.store().music.get(guild);
    if !valid(name) || !path.is_file() {
        return;
    }
    let Ok(ready) = Audio::File(path).prepare(&player.effects).await else {
        return;
    };
    let Ok(call) = connect(ctx, bot, guild, channel, true).await else {
        return;
    };
    let track = Track::new(ready.input).volume(player.effects.gain());
    let handle = call.lock().await.play(track);
    if let Some(voice) = songbird::get(ctx).await {
        let leave = LeaveAfter {
            voice,
            guild,
            player,
        };
        let _ = handle.add_event(Event::Track(TrackEvent::End), leave);
    }
}

pub(super) async fn command(
    ctx: &Context,
    cmd: &CommandInteraction,
    req: &Request<'_>,
) -> serenity::Result<()> {
    let (sub, options) = sub_args(cmd.data.options());
    let name = str_arg(&options, "name").trim().to_lowercase();
    match sub {
        "play" => return play(ctx, req, &name).await,
        "list" => return list(ctx, req).await,
        _ => {}
    }
    req.defer(ctx, true).await?;
    let allowed = req.may(Permissions::MANAGE_GUILD | Permissions::MANAGE_GUILD_EXPRESSIONS);
    let dir = folder(&library::root(), ctx.cache.current_user().id, req.guild);
    if sub == "intro" {
        let member = options.iter().find_map(|o| match o.value {
            ResolvedValue::User(user, _) => Some(user.id),
            _ => None,
        });
        let member = member.unwrap_or(req.user);
        if member != req.user && !allowed {
            let text = tr(
                "Für andere brauchst du das Recht „Server verwalten“ oder „Ausdrücke verwalten“.",
            );
            return req.say(ctx, text).await;
        }
        let player = req.player();
        if name.is_empty() {
            lock(&player.settings).intros.remove(&member.get());
            return req
                .say(
                    ctx,
                    say!(
                        "🔇 Kein Sound mehr für <@{member}>." | "🔇 No more sound for <@{member}>."
                    ),
                )
                .await;
        }
        if !valid(&name) || !file(&dir, &name).is_file() {
            return req.say(ctx, tr("Diesen Sound gibt es nicht.")).await;
        }
        let text = say!(
            "🔊 `{name}` läuft, wenn <@{member}> einen Sprachkanal betritt."
                | "🔊 `{name}` plays when <@{member}> joins a voice channel."
        );
        lock(&player.settings).intros.insert(member.get(), name);
        return req.say(ctx, text).await;
    }
    if !allowed {
        let text = tr("Dafür brauchst du das Recht „Server verwalten“ oder „Ausdrücke verwalten“.");
        return req.say(ctx, text).await;
    }
    if sub == "remove" {
        return remove(ctx, req, &dir, &name).await;
    }
    let attachment = options.iter().find_map(|o| match o.value {
        ResolvedValue::Attachment(a) => Some(a),
        _ => None,
    });
    let link = str_arg(&options, "link").trim();
    let start = int_arg(&options, "start").unwrap_or(0).max(0);
    let length = int_arg(&options, "dauer")
        .unwrap_or(MAX_SECONDS)
        .clamp(1, MAX_SECONDS);
    let clip = (start as u32, length as u32);
    let source = match (attachment, link) {
        (Some(a), "") => Source::File(a),
        (None, link) if !link.is_empty() => Source::Link(req.owner(), link),
        _ => {
            return req
                .say(
                    ctx,
                    tr("Gib entweder eine **datei** oder einen **link** an."),
                )
                .await
        }
    };
    if let Err(e) = save(&dir, &name, source, clip).await {
        return req.say(ctx, e).await;
    }
    let text = match req.guild.create_command(ctx, own_command(&name)).await {
        Ok(command) => say!("🔊 Gespeichert. Abspielen mit </{name}:{}>." | "🔊 Saved. Play it with </{name}:{}>.", command.id),
        Err(_) => say!(
            "🔊 Gespeichert. Discord hat den eigenen Befehl abgelehnt, `/sound play name:{name}` geht." | "🔊 Saved. Discord rejected the command of its own, `/sound play name:{name}` works."
        ),
    };
    req.say(ctx, text).await
}

enum Source<'a> {
    File(&'a serenity::all::Attachment),
    Link(Owner, &'a str),
    Data(&'a [u8]),
}

async fn save(dir: &Path, name: &str, source: Source<'_>, clip: (u32, u32)) -> Result<(), String> {
    if !valid(name) {
        return Err(tr(
            "Der Name darf nur Kleinbuchstaben, Ziffern, - und _ enthalten (höchstens 32 Zeichen).",
        )
        .into());
    }
    if reserved(name) {
        return Err(say!(
            "`/{name}` ist schon ein Befehl des Bots."
                | "`/{name}` is already a command of the bot."
        ));
    }
    let error = tr("Der Musikordner ist nicht beschreibbar.");
    fs::create_dir_all(dir).await.map_err(|_| error)?;
    let found = names(dir).await;
    if found.iter().any(|n| n == name) {
        return Err(say!(
            "`{name}` gibt es schon. Lösche den Sound zuerst mit `/manage sound remove`."
                | "`{name}` already exists. Delete the sound with `/manage sound remove` first."
        ));
    }
    if found.len() >= MAX_SOUNDS {
        return Err(say!(
            "Höchstens {MAX_SOUNDS} Sounds je Server." | "At most {MAX_SOUNDS} sounds per server."
        ));
    }
    let work = sources::WorkDir::create(dir).await?;
    let media = match source {
        Source::File(a) => {
            let path = work.path().join("upload");
            let data = upload::download(a).await?;
            fs::write(&path, data).await.map_err(|_| error)?;
            path
        }
        Source::Data(data) => {
            let path = work.path().join("upload");
            fs::write(&path, data).await.map_err(|_| error)?;
            path
        }
        Source::Link(owner, link) => sources::media(owner, link, work.path()).await?,
    };
    search::clip(&media, &file(dir, name), clip).await
}

async fn remove(ctx: &Context, req: &Request<'_>, dir: &Path, name: &str) -> serenity::Result<()> {
    if !valid(name) || fs::remove_file(file(dir, name)).await.is_err() {
        return req.say(ctx, tr("Diesen Sound gibt es nicht.")).await;
    }
    for command in req.guild.get_commands(ctx).await? {
        if command.name == name {
            req.guild.delete_command(ctx, command.id).await?;
        }
    }
    req.say(ctx, say!("🗑️ `{name}` gelöscht." | "🗑️ `{name}` deleted."))
        .await
}

pub(in crate::discord) async fn list(ctx: &Context, req: &Request<'_>) -> serenity::Result<()> {
    req.defer(ctx, true).await?;
    let dir = folder(&library::root(), ctx.cache.current_user().id, req.guild);
    let found = names(&dir).await;
    if found.is_empty() {
        let text = tr("Noch keine Sounds. Lege einen mit `/manage sound add` an, z. B. `name:airhorn` und eine Datei. Danach gibt es den Befehl `/airhorn`.");
        return req.say(ctx, text).await;
    }
    let rows = found
        .iter()
        .take(MAX_BUTTONS)
        .map(|name| {
            CreateButton::new(format!("menu:sound:{name}"))
                .label(name)
                .style(ButtonStyle::Secondary)
        })
        .collect::<Vec<_>>()
        .chunks(5)
        .map(|row| CreateActionRow::Buttons(row.to_vec()))
        .collect();
    let mut text = say!(
        "**Soundboard** · {} Sounds" | "**Soundboard** · {} sounds",
        found.len()
    );
    if found.len() > MAX_BUTTONS {
        text.push_str(tr("\nWeitere: "));
        let more: Vec<_> = found[MAX_BUTTONS..]
            .iter()
            .map(|n| format!("`/{n}`"))
            .collect();
        text.push_str(&more.join(" "));
    }
    req.finish(ctx, crate::discord::shorten(&text, 2000), rows)
        .await
}

/// Spielt den Clip über die laufende Musik, ohne sie zu unterbrechen.
pub(in crate::discord) async fn play(
    ctx: &Context,
    req: &Request<'_>,
    name: &str,
) -> serenity::Result<()> {
    req.defer(ctx, true).await?;
    if let Err(text) = req.check(super::Task::Soundboard, &[]) {
        return req.say(ctx, text).await;
    }
    let bot = ctx.cache.current_user().id;
    let path = file(&folder(&library::root(), bot, req.guild), name);
    if !valid(name) || !path.is_file() {
        return req.say(ctx, tr("Diesen Sound gibt es nicht mehr.")).await;
    }
    let effects = req.player().effects.clone();
    let ready = match Audio::File(path).prepare(&effects).await {
        Ok(ready) => ready,
        Err(e) => return req.say(ctx, e).await,
    };
    let call = match req.join(ctx).await {
        Ok(call) => call,
        Err(e) => return req.say(ctx, e).await,
    };
    let track = Track::new(ready.input).volume(effects.gain());
    call.lock().await.play(track);
    req.say(ctx, format!("🔊 `{name}`")).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_valid_commands() {
        for good in ["airhorn", "tüte-1", "con", "a"] {
            assert!(valid(good) && !reserved(good), "{good}");
        }
        let long = "a".repeat(33);
        for bad in ["", "Airhorn", "a b", "../x", "a/b", "a.b", long.as_str()] {
            assert!(!valid(bad), "{bad}");
        }
        for taken in ["play", "help", "menu", "sound", "volume", "ban"] {
            assert!(reserved(taken), "{taken}");
        }
    }

    #[tokio::test]
    #[ignore = "braucht Internet, yt-dlp und ffmpeg"]
    async fn clip_from_a_link_is_cut_and_playable() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let link = Source::Link(Owner::default(), "https://youtu.be/aqz-KE-bpKQ");
        save(&root, "hase", link, (60, 3)).await.unwrap();
        let path = file(&root, "hase");
        // Drei Sekunden mit 256 kbit/s sind knapp 100 KB, der ganze Film wäre 20 MB.
        let size = fs::metadata(&path).await.unwrap().len();
        assert!((10_000..200_000).contains(&size), "{size}");
        let ready = Audio::File(path)
            .prepare(&Default::default())
            .await
            .unwrap();
        assert!(ready.input.is_playable());
        // Die Länge kommt aus der Datei, darauf bauen Anzeige und Spulen auf.
        let length = ready.length.unwrap().as_millis();
        assert!((2900..3100).contains(&length), "{length}");
        drop(ready);
        assert_eq!(
            fs::read_dir(&root)
                .await
                .unwrap()
                .next_entry()
                .await
                .unwrap()
                .map(|e| e.file_name()),
            Some("sound-hase.ogg".into())
        );
        fs::remove_dir_all(root).await.unwrap();
    }

    #[tokio::test]
    async fn sounds_are_listed_per_server() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let dir = folder(&root, UserId::new(1), GuildId::new(2));
        fs::create_dir_all(&dir).await.unwrap();
        for name in ["zack", "airhorn"] {
            fs::write(file(&dir, name), b"x").await.unwrap();
        }
        fs::write(dir.join("fremd.ogg"), b"x").await.unwrap();
        assert_eq!(names(&dir).await, ["airhorn", "zack"]);
        let other = folder(&root, UserId::new(1), GuildId::new(3));
        assert!(names(&other).await.is_empty());
        let clip = (0, 1);
        let err = save(&dir, "zack", Source::Link(Owner::default(), "x"), clip).await;
        assert!(err.unwrap_err().contains("gibt es schon"));
        let err = save(&dir, "play", Source::Link(Owner::default(), "x"), clip).await;
        assert!(err.unwrap_err().contains("schon ein Befehl"));
        fs::remove_dir_all(root).await.unwrap();
    }
}
