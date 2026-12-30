//! Steuerung der Musik aus dem Dashboard.

use crate::discord::{language, tr};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serenity::all::{ChannelId, ChannelType, Context, GuildId};
use songbird::tracks::PlayMode;

use super::{
    audio::{EFFECTS, LEVELS, MAX_VOLUME},
    cookies::{Login, Owner},
    library, parse_url,
    player::{connect, label, listeners, Item, Player, SharedCall},
    seek,
    shelves::{pick, Pick},
    sources::{self, Entry},
    MAX_QUEUE, NOTHING_PLAYS,
};
use crate::manager::{lock, Bot};

const OFFLINE: &str = "Der Bot ist gerade nicht mit Discord verbunden.";
/// So viele Titel dürfen höchstens warten, bevor das Dashboard keine mehr annimmt.
const MAX_WAITING: usize = 500;
/// So viele Titel der Warteschlange zeigt das Dashboard.
const SHOWN: usize = 100;
const MAX_NAME: usize = 50;
const LIST_GONE: &str = "Diese Playlist gibt es nicht mehr.";

#[derive(Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
pub enum Order {
    Pause,
    Resume,
    Skip,
    Stop,
    Shuffle,
    Autoplay {
        on: bool,
    },
    Loop {
        value: String,
    },
    Seek {
        seconds: u32,
    },
    Remove {
        number: usize,
        /// Dieser Titel ist gemeint. Inzwischen kann die Liste weitergerückt sein.
        title: String,
    },
    Sound {
        name: String,
        value: String,
    },
    Play {
        query: String,
        channel: Option<ChannelId>,
    },
    /// Etwas aus „Zuletzt gespielt“ noch einmal.
    Recent {
        number: usize,
        /// Wie bei `Remove`.
        title: String,
        channel: Option<ChannelId>,
    },
    /// Leert „Zuletzt gespielt“.
    Forget,
    /// Reiht eine Playlist des Servers ein.
    List {
        name: String,
        channel: Option<ChannelId>,
    },
    /// Speichert die Warteschlange als neue Playlist des Servers.
    Keep {
        name: String,
    },
    /// Löscht eine Playlist des Servers.
    Drop {
        name: String,
    },
}

#[derive(Serialize)]
struct Place {
    id: ChannelId,
    name: String,
    listeners: usize,
}

#[derive(Serialize)]
struct Now {
    title: String,
    seconds: u64,
    /// Fehlt bei einem Livestream.
    length: Option<u64>,
    paused: bool,
    source: Source,
    /// Zum Merken, nur bei YouTube und Spotify.
    link: Option<String>,
}

/// Woher ein Titel kommt. Adressen und Cookies bleiben hier.
#[derive(Serialize)]
struct Source {
    /// Name oder Host der Seite, `file` bei eigenen Dateien.
    site: String,
    /// Wessen Cookies er brauchte. Fehlt, wenn yt-dlp nichts damit zu tun hatte.
    login: Option<Login>,
}

#[derive(Serialize)]
struct Waiting {
    number: usize,
    title: String,
}

#[derive(Serialize)]
struct Heard {
    number: usize,
    title: String,
    link: Option<String>,
}

/// Eine Playlist des Servers. Eigene Listen der Mitglieder zeigt das Dashboard nicht.
#[derive(Serialize)]
struct List {
    name: String,
    titles: usize,
}

/// Was das Dashboard zeigt.
#[derive(Serialize)]
pub struct State {
    channels: Vec<Place>,
    channel: Option<ChannelId>,
    now: Option<Now>,
    queue: Vec<Waiting>,
    /// Wartende Titel, auch die nicht gezeigten.
    waiting: usize,
    volume: u32,
    max_volume: u32,
    bass: &'static str,
    treble: &'static str,
    effect: &'static str,
    levels: Vec<&'static str>,
    effects: Vec<&'static str>,
    repeat: &'static str,
    autoplay: bool,
    /// Warum der letzte Titel nicht lief.
    notice: Option<String>,
    /// Die Verbindung zum Sprachkanal kommt gerade zurück.
    reconnecting: bool,
    recent: Vec<Heard>,
    playlists: Vec<List>,
}

fn live(bot: &Bot) -> Result<Context, String> {
    bot.store().music.live().ok_or_else(|| OFFLINE.into())
}

/// Die Verbindung, wenn der Bot gerade in einem Kanal ist oder dorthin zurückkehrt.
async fn call(ctx: &Context, player: &Player, guild: GuildId) -> Option<(SharedCall, ChannelId)> {
    let call = songbird::get(ctx).await?.get(guild)?;
    let channel = call.lock().await.current_channel();
    let channel = channel.map(|c| ChannelId::new(c.0.get()));
    Some((call, channel.or_else(|| player.lost())?))
}

fn channels(ctx: &Context, guild: GuildId) -> Vec<Place> {
    let Some(found) = ctx.cache.guild(guild) else {
        return vec![];
    };
    let voice = found.channels.values();
    let mut voice: Vec<_> = voice
        .filter(|c| c.kind == ChannelType::Voice)
        .map(|c| (c.position, c.id, c.name.clone()))
        .collect();
    // Vor dem nächsten Zugriff auf den Cache freigeben.
    drop(found);
    voice.sort();
    let place = |(_, id, name)| Place {
        id,
        name,
        listeners: listeners(&ctx.cache, guild, id).len(),
    };
    voice.into_iter().map(place).collect()
}

pub async fn state(bot: &Bot, guild: GuildId) -> Result<State, String> {
    let ctx = live(bot)?;
    let player = bot.store().music.get(guild);
    let connected = call(&ctx, &player, guild).await;
    let tracks = match &connected {
        Some((call, _)) => call.lock().await.queue().current_queue(),
        None => vec![],
    };
    let mut now = None;
    if let Some(track) = tracks.first() {
        let info = tokio::time::timeout(Duration::from_secs(1), track.get_info()).await;
        let item = track.data::<Item>();
        now = Some(Now {
            title: item.title.clone(),
            seconds: item.position().as_secs(),
            length: item.length.map(|l| l.as_secs()),
            paused: matches!(info, Ok(Ok(s)) if s.playing == PlayMode::Pause),
            source: Source {
                site: sources::site(&item.entry),
                login: item.login,
            },
            link: sources::public_link(&item.entry),
        });
    }
    let pending = player.pending();
    let loaded = tracks
        .iter()
        .skip(1)
        .map(|t| t.data::<Item>().title.clone());
    // Ohne laufenden Titel beginnt die Zählung trotzdem bei 1, wie in `/queue`.
    let all = loaded.chain(pending.iter().map(label));
    let queue = all
        .zip(1..)
        .map(|(title, number)| Waiting { number, title });
    let [bass, treble, effect] = player.effects.names();
    let recent = bot.store().shelves.read(guild, |own| {
        let recent = own.recent().iter().zip(1..);
        let recent = recent.map(|(entry, number)| Heard {
            number,
            title: label(entry),
            link: sources::public_link(entry),
        });
        recent.collect()
    });
    let playlists = {
        let settings = lock(&player.settings);
        let lists = settings.playlists.iter().map(|(name, list)| List {
            name: name.clone(),
            titles: list.tracks.len(),
        });
        lists.collect()
    };
    Ok(State {
        reconnecting: player.lost().is_some(),
        recent,
        playlists,
        channels: channels(&ctx, guild),
        channel: connected.map(|(_, channel)| channel),
        now,
        waiting: tracks.len().saturating_sub(1) + pending.len(),
        queue: queue.take(SHOWN).collect(),
        volume: player.effects.percent(),
        max_volume: MAX_VOLUME,
        bass,
        treble,
        effect,
        levels: LEVELS.iter().map(|(name, _)| *name).collect(),
        effects: EFFECTS.iter().map(|(name, _)| *name).collect(),
        repeat: player.repeat().name(),
        autoplay: player.autoplay(),
        notice: player
            .notice()
            .map(|text| language::within(&bot.store(), guild, || sources::advice(text))),
    })
}

/// Führt einen Auftrag aus. `Err`: der Grund für das Dashboard.
pub async fn act(bot: &Bot, guild: GuildId, order: Order) -> Result<(), String> {
    let ctx = live(bot)?;
    let player = bot.store().music.get(guild);
    let connected = call(&ctx, &player, guild).await;
    let place = |wanted| connected.as_ref().map(|(_, channel)| *channel).or(wanted);
    match order {
        Order::Play { query, channel } => {
            let channel = free(&ctx, bot, guild, place(channel))?;
            let entry = find(Owner::new(&bot.id, guild), &query).await?;
            return play(&ctx, bot, guild, vec![entry], channel).await;
        }
        Order::Recent {
            number,
            title,
            channel,
        } => {
            let channel = free(&ctx, bot, guild, place(channel))?;
            let entry = bot.store().shelves.read(guild, |own| {
                let index = number.checked_sub(1)?;
                own.recent().get(index).cloned()
            });
            let entry = entry.filter(|entry| label(entry) == title);
            let entry =
                entry.ok_or("Die Liste hat sich gerade geändert. Versuche es noch einmal.")?;
            return play(&ctx, bot, guild, vec![entry], channel).await;
        }
        Order::Forget => {
            bot.store().shelves.with(guild, |own| own.forget_recent());
            return Ok(());
        }
        Order::List { name, channel } => {
            let channel = free(&ctx, bot, guild, place(channel))?;
            let list = lock(&player.settings).playlists.get(&name).cloned();
            let tracks = list.ok_or(LIST_GONE)?.tracks;
            return play(&ctx, bot, guild, tracks, channel).await;
        }
        Order::Keep { name } => {
            let name = list_name(&name)?;
            if lock(&player.settings).playlists.contains_key(&name) {
                return Err("Eine Playlist mit diesem Namen gibt es schon.".into());
            }
            let call = connected.as_ref().map(|(call, _)| call);
            let tracks = player.whole_queue(call).await;
            if tracks.is_empty() {
                return Err("Die Warteschlange ist leer.".into());
            }
            return player.save_playlist(&name, None, false, tracks).map(drop);
        }
        Order::Drop { name } => {
            let gone = lock(&player.settings).playlists.remove(&name);
            return gone.map(drop).ok_or_else(|| LIST_GONE.into());
        }
        Order::Autoplay { on } => {
            player.set_autoplay(on);
            return Ok(());
        }
        Order::Sound { name, value } => {
            if !is_sound(&name, &value) {
                return Err("Diesen Klang gibt es nicht.".into());
            }
            player.effects.adjust(&name, &value);
            if let Some((call, _)) = connected {
                player.update_sound(&call).await;
            }
            player.refresh();
            return Ok(());
        }
        _ => {}
    }
    let (call, _) = connected.ok_or(NOTHING_PLAYS)?;
    match order {
        Order::Stop => {
            if player.home().is_some() {
                player.clear(&call).await;
            } else if let Some(voice) = songbird::get(&ctx).await {
                player.leave(&voice, guild).await;
            }
            return Ok(());
        }
        Order::Loop { value } => {
            player.set_repeat(&call, &value).await;
            return Ok(());
        }
        Order::Shuffle => {
            player.shuffle(&call).await;
            return Ok(());
        }
        Order::Remove { number, title } => {
            let gone = player.remove(&call, number, Some(&title)).await;
            let text = "Die Warteschlange hat sich gerade geändert. Versuche es noch einmal.";
            return gone.map(drop).ok_or_else(|| text.into());
        }
        _ => {}
    }
    let queue = call.lock().await.queue().clone();
    let current = queue.current().ok_or(NOTHING_PLAYS)?;
    let done = match order {
        Order::Pause => queue.pause().is_ok(),
        Order::Resume => queue.resume().is_ok(),
        Order::Seek { seconds } => {
            let item = current.data::<Item>();
            return seek(&current, &item, &seconds.to_string()).await.map(drop);
        }
        _ => current.stop().is_ok(),
    };
    player.refresh();
    match done {
        true => Ok(()),
        false => Err(tr("Der Titel ist bereits zu Ende.").into()),
    }
}

fn is_sound(name: &str, value: &str) -> bool {
    match name {
        "volume" => value.parse().is_ok_and(|n: u32| n <= MAX_VOLUME),
        "bass" | "treble" => LEVELS.iter().any(|(n, _)| *n == value),
        "effect" => EFFECTS.iter().any(|(n, _)| *n == value),
        _ => false,
    }
}

/// Was Gäste ohne Konto wünschen dürfen: ein Suchtext, ein YouTube-Video oder ein
/// Spotify-Titel. Andere Adressen riefe sonst der Server für Fremde auf, und eine Playlist
/// füllte die Warteschlange auf einmal.
pub fn wish(query: &str) -> Result<String, String> {
    let query = query.trim();
    let length = query.chars().count();
    if !(2..=200).contains(&length) || query.chars().any(char::is_control) {
        return Err("Gib einen Titel mit 2 bis 200 Zeichen ein.".into());
    }
    if !query.contains("://") {
        return Ok(query.to_owned());
    }
    let only = "Hier gehen ein Titel als Text, ein YouTube-Video oder ein Spotify-Titel.";
    let url = parse_url(query).ok_or(only)?;
    match library::identify(&url) {
        Ok(Some(item)) => Ok(item.link()),
        _ => Err(only.into()),
    }
}

/// Link oder Suchtext. Laden und einreihen übernimmt der Player.
async fn find(owner: Owner, query: &str) -> Result<Entry, String> {
    let query = query.trim();
    if query.is_empty() || query.chars().count() > 1000 {
        return Err("Gib einen Link oder einen Titel ein.".into());
    }
    if query.contains("://") {
        let url = parse_url(query).ok_or(tr("Ungültiger Audiolink."))?;
        return Ok(Entry::new(url.to_string()));
    }
    let found = sources::youtube_search(owner, query, 1).await;
    let found = found.ok_or("Die Suche braucht yt-dlp auf dem Server. Links gehen auch ohne.")?;
    let first = found.into_iter().next();
    first.ok_or_else(|| "Dazu wurde nichts gefunden.".into())
}

/// Name einer neuen Playlist, so wie ihn auch `/playlist save` speichert.
fn list_name(name: &str) -> Result<String, String> {
    match pick(name) {
        Pick::Server(name) if (1..=MAX_NAME).contains(&name.chars().count()) => Ok(name),
        _ => Err(format!("Gib einen Namen mit 1 bis {MAX_NAME} Zeichen ein.")),
    }
}

/// Der Kanal, wenn dort noch Titel dazukommen dürfen.
fn free(
    ctx: &Context,
    bot: &Bot,
    guild: GuildId,
    channel: Option<ChannelId>,
) -> Result<ChannelId, String> {
    let channel = channel.ok_or("Wähle zuerst einen Sprachkanal.")?;
    if !channels(ctx, guild).iter().any(|c| c.id == channel) {
        return Err("Diesen Sprachkanal gibt es nicht.".into());
    }
    let player = bot.store().music.get(guild);
    if player.pending().len() + MAX_QUEUE >= MAX_WAITING {
        return Err("Die Warteschlange ist voll.".into());
    }
    Ok(channel)
}

async fn play(
    ctx: &Context,
    bot: &Bot,
    guild: GuildId,
    tracks: Vec<Entry>,
    channel: ChannelId,
) -> Result<(), String> {
    connect(ctx, bot, guild, channel, false).await?;
    bot.store().music.get(guild).wish(tracks);
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn orders_are_strict() {
        let read = |v| serde_json::from_value::<Order>(v);
        for good in [
            json!({"action": "pause"}),
            json!({"action": "seek", "seconds": 90}),
            json!({"action": "remove", "number": 1, "title": "x"}),
            json!({"action": "play", "query": "x"}),
            json!({"action": "sound", "name": "bass", "value": "stark"}),
            json!({"action": "recent", "number": 1, "title": "x"}),
            json!({"action": "forget"}),
            json!({"action": "list", "name": "party", "channel": "5"}),
            json!({"action": "keep", "name": "party"}),
            json!({"action": "drop", "name": "party"}),
        ] {
            assert!(read(good.clone()).is_ok(), "{good}");
        }
        for bad in [
            json!({}),
            json!({"action": "leave"}),
            json!({"action": "seek", "seconds": -1}),
            json!({"action": "play", "query": "x", "args": "--exec"}),
        ] {
            assert!(read(bad.clone()).is_err(), "{bad}");
        }
    }

    #[test]
    fn guests_only_wish_single_titles_from_known_places() {
        assert_eq!(wish(" Lied eins ").unwrap(), "Lied eins");
        assert_eq!(
            wish("https://youtu.be/aqz-KE-bpKQ?list=PL1").unwrap(),
            "https://www.youtube.com/watch?v=aqz-KE-bpKQ"
        );
        for bad in [
            "",
            "x",
            "https://example.com/a.mp3",
            "http://127.0.0.1/a.mp3",
            "https://www.youtube.com/playlist?list=PL1",
            "https://youtube.com.example.org/watch?v=aqz-KE-bpKQ",
            "file:///etc/passwd",
            "local://0123456789abcdef",
            "a\nb",
        ] {
            assert!(wish(bad).is_err(), "{bad}");
        }
        assert!(wish(&"x".repeat(201)).is_err());
    }

    #[test]
    fn sources_never_tell_paths_or_secrets() {
        let site = |link: &str| sources::site(&Entry::new(link));
        for (link, wanted) in [
            ("https://youtu.be/aqz-KE-bpKQ?si=GEHEIM", "YouTube"),
            ("https://www.youtube.com/playlist?list=PL1", "YouTube"),
            (
                "https://open.spotify.com/track/0123456789012345678901",
                "Spotify",
            ),
            (
                "https://nutzer:GEHEIM@www.example.org/GEHEIM?token=GEHEIM",
                "example.org",
            ),
            ("local://0123456789abcdef", "file"),
            ("ytsearch1:GEHEIM", ""),
        ] {
            assert_eq!(site(link), wanted, "{link}");
        }
        let link = |link: &str| sources::public_link(&Entry::new(link));
        assert_eq!(
            link("https://youtu.be/aqz-KE-bpKQ?si=GEHEIM").as_deref(),
            Some("https://www.youtube.com/watch?v=aqz-KE-bpKQ")
        );
        for other in [
            "https://example.org/a.mp3?token=GEHEIM",
            "local://0123456789abcdef",
        ] {
            assert_eq!(link(other), None, "{other}");
        }
        let source = Source {
            site: site("https://example.org/x"),
            login: Some(Login::Server),
        };
        let shown = serde_json::to_value(source).unwrap();
        assert_eq!(shown, json!({"site": "example.org", "login": "server"}));
    }

    #[test]
    fn list_names_match_those_from_discord() {
        assert_eq!(list_name(" Party `x` ").unwrap(), "party x");
        for bad in ["", " ` ", "🔒 geheim", "⭐ x", &"x".repeat(51)] {
            assert!(list_name(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn only_known_sounds() {
        assert!(is_sound("volume", "0") && is_sound("volume", &MAX_VOLUME.to_string()));
        assert!(is_sound("bass", LEVELS[1].0) && is_sound("effect", EFFECTS[1].0));
        for (name, value) in [
            ("volume", "9999"),
            ("volume", "-1"),
            ("volume", "laut"),
            ("bass", ""),
            ("effect", "x"),
            ("speed", "1"),
        ] {
            assert!(!is_sound(name, value), "{name} {value}");
        }
    }

    #[tokio::test]
    async fn only_public_links_reach_the_player() {
        for bad in [
            "",
            "  ",
            "file:///etc/passwd",
            "local://0123456789abcdef",
            "http://127.0.0.1/x.mp3",
            "http://169.254.169.254/",
            "--exec://x",
        ] {
            assert!(find(Owner::default(), bad).await.is_err(), "{bad}");
        }
        let entry = find(Owner::default(), " https://example.com/a.mp3 ")
            .await
            .unwrap();
        assert_eq!(entry.link, "https://example.com/a.mp3");
    }

    #[tokio::test]
    async fn a_stopped_bot_cannot_be_steered() {
        let bot = Bot::for_test(&["music"]);
        let guild = GuildId::new(5);
        assert_eq!(state(&bot, guild).await.err().unwrap(), OFFLINE);
        assert_eq!(act(&bot, guild, Order::Skip).await.unwrap_err(), OFFLINE);
    }
}
