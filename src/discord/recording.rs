//! Aufnahme eines Sprachkanals. Aufgenommen wird nur, wer selbst zugestimmt hat.

use crate::discord::{speak, tr};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{BufWriter, Write},
    path::PathBuf,
    process::Stdio,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

use serenity::{
    all::{
        ButtonStyle, ChannelId, CommandInteraction, ComponentInteraction, Context,
        CreateAttachment, CreateMessage, EditMessage, GuildId, MessageId, Permissions, UserId,
        VoiceState,
    },
    async_trait,
};
use songbird::{
    driver::{Channels, DecodeConfig, DecodeMode, SampleRate},
    Config, CoreEvent, Event, EventContext, EventHandler,
};
use tokio::process::Command;

use super::{
    finish,
    kit::{self, allowed, button, rows},
    music::{connect, listeners, search::ffmpeg},
    reply, rooms,
};
use crate::manager::{lock, Bot};

const MAX_LENGTH: Duration = Duration::from_secs(45 * 60);
/// Werte je 20 ms bei 48 kHz mono.
const FRAME: usize = 960;
/// Knapp unter dem, was Discord ohne Boosts als Datei annimmt.
const MAX_FILE: u64 = 9_000_000;

/// Laufende Aufnahmen, höchstens eine je Server.
#[derive(Default)]
pub struct Recordings(Mutex<HashMap<GuildId, Arc<Recording>>>);

impl Recordings {
    fn get(&self, guild: GuildId) -> Option<Arc<Recording>> {
        lock(&self.0).get(&guild).cloned()
    }

    fn take(&self, guild: GuildId) -> Option<Arc<Recording>> {
        lock(&self.0).remove(&guild)
    }
}

struct Recording {
    voice: ChannelId,
    text: ChannelId,
    started: Instant,
    message: Mutex<Option<MessageId>>,
    agreed: Mutex<HashSet<UserId>>,
    /// Discord kennzeichnet Tonpakete mit einer Nummer statt mit dem Mitglied.
    speakers: Mutex<HashMap<u32, UserId>>,
    file: Mutex<BufWriter<File>>,
    path: PathBuf,
    heard: AtomicBool,
}

impl Drop for Recording {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

impl Recording {
    fn create(voice: ChannelId, text: ChannelId, by: UserId) -> std::io::Result<Self> {
        let path = std::env::temp_dir().join(format!("discord-bmi-{}.pcm", uuid::Uuid::new_v4()));
        let file = File::options().write(true).create_new(true).open(&path)?;
        Ok(Self {
            voice,
            text,
            started: Instant::now(),
            message: Mutex::default(),
            agreed: Mutex::new(HashSet::from([by])),
            speakers: Mutex::default(),
            file: Mutex::new(BufWriter::with_capacity(1 << 18, file)),
            path,
            heard: AtomicBool::new(false),
        })
    }

    /// Mischt, was die Zustimmenden in diesen 20 ms sagen.
    fn write<'a>(&self, voices: impl Iterator<Item = (u32, &'a [i16])>) {
        let mut sum = [0i32; FRAME];
        for (ssrc, samples) in voices {
            let user = lock(&self.speakers).get(&ssrc).copied();
            if !user.is_some_and(|u| lock(&self.agreed).contains(&u)) {
                continue;
            }
            self.heard.store(true, Ordering::Relaxed);
            for (total, sample) in sum.iter_mut().zip(samples) {
                *total += i32::from(*sample);
            }
        }
        let mut file = lock(&self.file);
        for value in sum {
            let value = value.clamp(i16::MIN.into(), i16::MAX.into()) as i16;
            let _ = file.write_all(&value.to_le_bytes());
        }
    }

    fn notice(&self) -> String {
        let agreed = lock(&self.agreed);
        let names = agreed.iter().map(|u| format!("<@{u}>"));
        say!(
            "🔴 **Aufnahme in <#{}> läuft** seit <t:{}:R>.\nAufgenommen wird nur, wer hier zustimmt. Wer die Zustimmung zurücknimmt, ist ab dann nicht mehr zu hören.\nZugestimmt: {}" | "🔴 **Recording in <#{}>** since <t:{}:R>.\nOnly people who agree here are recorded. Anyone who withdraws their consent is no longer heard from then on.\nAgreed: {}",
            self.voice,
            kit::now().saturating_sub(self.started.elapsed().as_secs()),
            names.collect::<Vec<_>>().join(", ")
        )
    }
}

struct Ear(std::sync::Weak<Recording>);

#[async_trait]
impl EventHandler for Ear {
    async fn act(&self, event: &EventContext<'_>) -> Option<Event> {
        let Some(recording) = self.0.upgrade() else {
            return Some(Event::Cancel);
        };
        match event {
            EventContext::SpeakingStateUpdate(s) => {
                if let Some(user) = s.user_id {
                    lock(&recording.speakers).insert(s.ssrc, UserId::new(user.0));
                }
            }
            EventContext::VoiceTick(tick) if recording.started.elapsed() < MAX_LENGTH => {
                let voices = tick.speaking.iter();
                recording.write(
                    voices.filter_map(|(ssrc, v)| Some((*ssrc, v.decoded_voice.as_deref()?))),
                );
            }
            _ => {}
        }
        None
    }
}

fn buttons() -> Vec<serenity::all::CreateActionRow> {
    rows(vec![
        button("record:yes", tr("Ich stimme zu"), ButtonStyle::Success),
        button("record:no", tr("Nicht aufnehmen"), ButtonStyle::Secondary),
    ])
}

pub async fn start(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
) -> serenity::Result<()> {
    if !allowed(cmd, Permissions::MOVE_MEMBERS) {
        return reply(
            ctx,
            cmd,
            tr("Dafür brauchst du „Mitglieder verschieben“."),
            true,
        )
        .await;
    }
    let Some(channel) = rooms::here(ctx, guild, cmd.user.id) else {
        return reply(ctx, cmd, tr("Du musst in einem Sprachkanal sein."), true).await;
    };
    cmd.defer(ctx).await?;
    let store = bot.store();
    if store.recordings.get(guild).is_some() {
        return finish(ctx, cmd, tr("Es läuft schon eine Aufnahme.")).await;
    }
    let Some(voice) = songbird::get(ctx).await else {
        return finish(ctx, cmd, tr("Sprache ist nicht verfügbar.")).await;
    };
    let player = store.music.get(guild);
    if let Some(call) = voice.get(guild) {
        if !call.lock().await.queue().is_empty() {
            return finish(ctx, cmd, tr("Beende zuerst die Musik mit `/stop`.")).await;
        }
        // Wer spricht, erfährt der Bot nur bei einer neuen Verbindung zuverlässig.
        player.leave(&voice, guild).await;
    }
    let recording = match Recording::create(channel, cmd.channel_id, cmd.user.id) {
        Ok(r) => Arc::new(r),
        Err(_) => return finish(ctx, cmd, tr("Die Aufnahme lässt sich nicht speichern.")).await,
    };
    {
        let call = voice.get_or_insert(guild);
        let mut call = call.lock().await;
        let mode = DecodeMode::Decode(DecodeConfig::new(Channels::Mono, SampleRate::Hz48000));
        call.set_config(Config::default().decode_mode(mode));
        for event in [CoreEvent::SpeakingStateUpdate, CoreEvent::VoiceTick] {
            call.add_global_event(event.into(), Ear(Arc::downgrade(&recording)));
        }
    }
    player.hear.store(true, Ordering::Relaxed);
    let joined = connect(ctx, bot, guild, channel, false).await;
    player.hear.store(false, Ordering::Relaxed);
    if let Err(e) = joined {
        return finish(ctx, cmd, e).await;
    }
    // Der Hinweis muss stehen, sonst wird nicht aufgenommen.
    let users = listeners(&ctx.cache, guild, channel);
    let calls = users.iter().map(|u| format!("<@{u}>")).collect::<Vec<_>>();
    let notice = format!("{}\n{}", recording.notice(), calls.join(" "));
    let message = kit::message(notice)
        .allowed_mentions(serenity::all::CreateAllowedMentions::new().users(users))
        .components(buttons());
    match cmd.channel_id.send_message(ctx, message).await {
        Ok(m) => *lock(&recording.message) = Some(m.id),
        Err(_) => {
            player.leave(&voice, guild).await;
            let text =
                tr("Ich darf hier nicht schreiben. Ohne sichtbaren Hinweis nehme ich nicht auf.");
            return finish(ctx, cmd, text).await;
        }
    }
    lock(&store.recordings.0).insert(guild, recording);
    let text = tr("🔴 Aufnahme gestartet. `/record stop` beendet sie, spätestens nach 45 Minuten endet sie von selbst.");
    finish(ctx, cmd, text).await
}

pub async fn on_button(ctx: &Context, bot: &Bot, c: &ComponentInteraction) -> serenity::Result<()> {
    let recording = c.guild_id.and_then(|g| bot.store().recordings.get(g));
    let own = |r: &Arc<Recording>| *lock(&r.message) == Some(c.message.id);
    let Some(recording) = recording.filter(own) else {
        return kit::whisper(ctx, c, tr("Diese Aufnahme ist schon beendet.")).await;
    };
    {
        let mut agreed = lock(&recording.agreed);
        match c.data.custom_id.as_str() {
            "record:yes" => agreed.insert(c.user.id),
            _ => agreed.remove(&c.user.id),
        };
    }
    let message = kit::response(recording.notice(), false).components(buttons());
    kit::replace(ctx, c, message).await
}

/// Weist Neuankömmlinge auf die laufende Aufnahme hin.
pub async fn on_voice(ctx: &Context, bot: &Bot, old: Option<&VoiceState>, new: &VoiceState) {
    let recording = new.guild_id.and_then(|g| bot.store().recordings.get(g));
    let Some(r) = recording else {
        return;
    };
    let came = new.channel_id == Some(r.voice) && old.and_then(|o| o.channel_id) != new.channel_id;
    if !came || new.member.as_ref().is_some_and(|m| m.user.bot) {
        return;
    }
    let user = new.user_id;
    let text = say!("🔴 <@{user}>, in <#{}> läuft eine Aufnahme. Du wirst nur aufgenommen, wenn du oben zustimmst." | "🔴 <@{user}>, a recording is running in <#{}>. You are only recorded if you agree above.", r.voice);
    let mentions = serenity::all::CreateAllowedMentions::new().users([user]);
    let message = kit::message(text).allowed_mentions(mentions);
    crate::journal::tell(
        "voice",
        "Hinweis auf die Aufnahme",
        r.text.send_message(ctx, message).await,
    );
}

pub async fn stop(
    ctx: &Context,
    bot: &Bot,
    cmd: &CommandInteraction,
    guild: GuildId,
    discard: bool,
) -> serenity::Result<()> {
    let store = bot.store();
    let Some(r) = store.recordings.get(guild) else {
        return reply(ctx, cmd, tr("Es läuft keine Aufnahme."), true).await;
    };
    let present = rooms::here(ctx, guild, cmd.user.id) == Some(r.voice);
    if !present && !allowed(cmd, Permissions::MOVE_MEMBERS) {
        return reply(
            ctx,
            cmd,
            tr("Das dürfen nur Personen im aufgenommenen Kanal."),
            true,
        )
        .await;
    }
    cmd.defer_ephemeral(ctx).await?;
    end(ctx, bot, guild, discard).await;
    finish(ctx, cmd, tr("⏹️ Aufnahme beendet.")).await
}

/// Beendet zu lange und verwaiste Aufnahmen.
pub async fn tick(ctx: &Context, bot: &Bot) {
    let store = bot.store();
    let all: Vec<_> = {
        let all = lock(&store.recordings.0);
        all.iter().map(|(g, r)| (*g, r.clone())).collect()
    };
    for (guild, r) in all {
        let connected = match songbird::get(ctx).await.and_then(|v| v.get(guild)) {
            Some(call) => call.lock().await.current_channel().is_some(),
            None => false,
        };
        if !connected || r.started.elapsed() >= MAX_LENGTH {
            drop(r);
            speak(&bot.store(), Some(guild), end(ctx, bot, guild, false)).await;
        }
    }
}

async fn end(ctx: &Context, bot: &Bot, guild: GuildId, discard: bool) {
    let store = bot.store();
    let Some(r) = store.recordings.take(guild) else {
        return;
    };
    if let Some(voice) = songbird::get(ctx).await {
        store.music.get(guild).leave(&voice, guild).await;
    }
    if let Some(id) = lock(&r.message).take() {
        let text = say!(
            "⏹️ Aufnahme in <#{}> beendet." | "⏹️ Recording in <#{}> ended.",
            r.voice
        );
        let edit = EditMessage::new().content(text).components(vec![]);
        let (ctx, channel) = (ctx.clone(), r.text);
        tokio::spawn(async move { channel.edit_message(&ctx, id, edit).await.map(drop) });
    }
    let text = match () {
        _ if discard => tr("🗑️ Die Aufnahme wurde verworfen."),
        _ if !r.heard.load(Ordering::Relaxed) => {
            tr("Die Aufnahme war leer: Niemand, der zugestimmt hat, war zu hören.")
        }
        _ => match encode(&r).await {
            Some(data) => {
                let file = CreateAttachment::bytes(data, "aufnahme.ogg");
                let message = CreateMessage::new()
                    .content(tr("🎙️ Eure Aufnahme:"))
                    .add_file(file);
                match r.text.send_message(ctx, message).await {
                    Ok(_) => return,
                    Err(_) => tr("Die Aufnahme ließ sich nicht senden. Ich brauche hier das Recht „Dateien anhängen“."),
                }
            }
            None => tr("Die Aufnahme ließ sich nicht umwandeln."),
        },
    };
    crate::journal::tell(
        "voice",
        "Aufnahme senden",
        r.text.send_message(ctx, kit::message(text)).await,
    );
}

/// Bitrate, mit der die Datei sicher klein genug wird.
fn bitrate(bytes: u64) -> u64 {
    let seconds = (bytes / (48_000 * 2)).max(1);
    (MAX_FILE * 8 / seconds).min(64_000)
}

async fn encode(r: &Recording) -> Option<Vec<u8>> {
    lock(&r.file).flush().ok()?;
    let size = tokio::fs::metadata(&r.path).await.ok()?.len();
    let out = r.path.with_extension("ogg");
    let mut cmd = Command::new(ffmpeg());
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    cmd.args([
        "-nostdin", "-v", "error", "-y", "-f", "s16le", "-ar", "48000", "-ac", "1", "-i",
    ])
    .arg(&r.path)
    .args([
        "-c:a",
        "libopus",
        "-application",
        "voip",
        "-b:a",
        &bitrate(size).to_string(),
    ])
    .arg(&out)
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::null())
    .kill_on_drop(true);
    let run = tokio::time::timeout(Duration::from_secs(300), cmd.status()).await;
    let done = run.is_ok_and(|s| s.is_ok_and(|s| s.success()));
    let data = tokio::fs::read(&out).await.ok();
    let _ = tokio::fs::remove_file(&out).await;
    data.filter(|_| done)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recording() -> Recording {
        Recording::create(ChannelId::new(1), ChannelId::new(2), UserId::new(1)).unwrap()
    }

    fn written(r: &Recording) -> Vec<i16> {
        lock(&r.file).flush().unwrap();
        let data = std::fs::read(&r.path).unwrap();
        data.chunks(2)
            .map(|b| i16::from_le_bytes([b[0], b[1]]))
            .collect()
    }

    #[test]
    fn only_people_who_agreed_are_recorded() {
        let r = recording();
        let (a, b) = ([1000i16; FRAME], [500i16; FRAME]);
        let voices = || [(10, &a[..]), (20, &b[..]), (30, &b[..])].into_iter();
        // Noch weiß niemand, wem die Nummern gehören.
        r.write(voices());
        assert!(!r.heard.load(Ordering::Relaxed));
        lock(&r.speakers).extend([(10, UserId::new(1)), (20, UserId::new(2))]);
        r.write(voices());
        lock(&r.agreed).insert(UserId::new(2));
        r.write(voices());
        lock(&r.agreed).clear();
        r.write(voices());
        let all = written(&r);
        let at = |i: usize| all[i * FRAME];
        assert_eq!([at(0), at(1), at(2), at(3)], [0, 1000, 1500, 0]);
        let path = r.path.clone();
        drop(r);
        assert!(!path.exists());
    }

    #[test]
    fn long_recordings_still_fit_into_a_message() {
        let bytes = MAX_LENGTH.as_secs() * 96_000;
        assert!(bitrate(bytes) * MAX_LENGTH.as_secs() / 8 <= MAX_FILE);
        assert!(bitrate(bytes) >= 24_000);
        assert_eq!(bitrate(0), 64_000);
    }

    #[tokio::test]
    #[ignore = "braucht ffmpeg"]
    async fn recording_becomes_a_file() {
        let r = recording();
        lock(&r.speakers).insert(10, UserId::new(1));
        let tone: Vec<i16> = (0..FRAME)
            .map(|i| ((i as f32 / 8.0).sin() * 9000.0) as i16)
            .collect();
        for _ in 0..100 {
            r.write([(10, &tone[..])].into_iter());
        }
        let data = encode(&r).await.unwrap();
        assert!(
            data.starts_with(b"OggS") && data.len() > 5000,
            "{}",
            data.len()
        );
    }
}
