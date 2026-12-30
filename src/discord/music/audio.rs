//! Klang je Server, im laufenden Titel verstellbar.
//!
//! Unveränderte Titel kann songbird als Opus direkt weiterreichen. Nach Klangänderungen
//! bleibt der laufende Titel bis zum Ende im selben Decoder.
use super::{cookies::Jar, search, sources::Live};
use crate::discord::tr;
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use serenity::async_trait;
use songbird::input::{
    codecs::{get_codec_registry, get_probe},
    AsyncAdapterStream, AsyncReadOnlySource, AudioStream, AudioStreamError, Compose, File,
    HttpRequest, Input, LiveInput, RawAdapter,
};
use std::{
    borrow::Cow,
    f32::consts::{PI, SQRT_2},
    io::ErrorKind,
    path::PathBuf,
    pin::Pin,
    process::Stdio,
    sync::{
        atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed},
        Arc,
    },
    task::{ready, Context, Poll},
    time::Duration,
};
use symphonia::core::{
    audio::{AudioBuffer, AudioBufferRef, Signal},
    codecs::{CodecDescriptor, CodecParameters, Decoder, DecoderOptions, FinalizeResult},
    errors::Result as SymphResult,
    formats::{Cue, FormatOptions, FormatReader, Packet, SeekMode, SeekTo, SeekedTo, Track},
    io::{MediaSource, MediaSourceStream},
    meta::Metadata,
    units::TimeBase,
};
use tokio::{
    io::{AsyncRead, AsyncWriteExt, ReadBuf},
    process::{Child, ChildStdout},
    task::AbortHandle,
};

/// Bitrate, wenn Discord-Ton neu kodiert werden muss.
pub(super) const BITRATE: i32 = 256_000;
pub(super) const MAX_VOLUME: u32 = 200;
/// Name und Anhebung in Dezibel, für Bass und Höhen.
pub(super) const LEVELS: [(&str, f32); 4] = [
    ("aus", 0.0),
    ("leicht", 5.0),
    ("mittel", 9.0),
    ("stark", 13.0),
];
/// Tempo in Prozent. Ganze Schritte halten die Position auch nach vielen Wechseln exakt.
pub(super) const EFFECTS: [(&str, usize); 4] = [
    ("aus", 100),
    ("nightcore", 125),
    ("slowed", 85),
    ("8d", 100),
];
const ROTATING: usize = 3;
const BASS_HZ: f32 = 100.0;
const TREBLE_HZ: f32 = 6000.0;
/// So lange dauert eine Runde um den Kopf.
const ROTATION_SECONDS: f32 = 9.0;
const RATE: u32 = 48_000;
/// Zwei `f32` je Zeitpunkt.
const FRAME: usize = 8;

/// Gespeicherte Einstellungen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sound {
    percent: u32,
    bass: usize,
    treble: usize,
    effect: usize,
}

impl Default for Sound {
    fn default() -> Self {
        Self {
            percent: 100,
            bass: 0,
            treble: 0,
            effect: 0,
        }
    }
}

/// Ein Klang mit Namen statt Nummern, für Formulare.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Tone {
    volume: u32,
    bass: String,
    treble: String,
    effect: String,
}

impl From<Sound> for Tone {
    fn from(sound: Sound) -> Self {
        let [bass, treble, effect] = sound.names().map(str::to_owned);
        Self {
            volume: sound.percent,
            bass,
            treble,
            effect,
        }
    }
}

impl Tone {
    /// `None`: Eine Angabe gibt es nicht.
    pub fn read(&self) -> Option<Sound> {
        fn at<T>(all: &[(&str, T)], name: &str) -> Option<usize> {
            all.iter().position(|(n, _)| *n == name)
        }
        Some(Sound {
            percent: Some(self.volume).filter(|n| *n <= MAX_VOLUME)?,
            bass: at(&LEVELS, &self.bass)?,
            treble: at(&LEVELS, &self.treble)?,
            effect: at(&EFFECTS, &self.effect)?,
        })
    }
}

impl Sound {
    /// Gewählte Stufen von Bass, Höhen und Effekt.
    fn names(self) -> [&'static str; 3] {
        [
            LEVELS[self.bass % LEVELS.len()].0,
            LEVELS[self.treble % LEVELS.len()].0,
            EFFECTS[self.effect % EFFECTS.len()].0,
        ]
    }
}

pub(super) struct Effects {
    percent: AtomicU32,
    bass: AtomicUsize,
    treble: AtomicUsize,
    effect: AtomicUsize,
}

impl Default for Effects {
    fn default() -> Self {
        Self::load(Sound::default())
    }
}

/// Gewählte Stufe. Ohne gültigen Namen geht es eine Stufe weiter (Schaltfläche).
fn choose<T>(current: &AtomicUsize, all: &[(&str, T)], name: &str) {
    let next = all.iter().position(|(n, _)| *n == name);
    let next = next.unwrap_or_else(|| (current.load(Relaxed) + 1) % all.len());
    current.store(next, Relaxed);
}

impl Effects {
    pub fn load(sound: Sound) -> Self {
        Self {
            percent: AtomicU32::new(sound.percent.min(MAX_VOLUME)),
            bass: AtomicUsize::new(sound.bass % LEVELS.len()),
            treble: AtomicUsize::new(sound.treble % LEVELS.len()),
            effect: AtomicUsize::new(sound.effect % EFFECTS.len()),
        }
    }

    pub fn save(&self) -> Sound {
        Sound {
            percent: self.percent.load(Relaxed),
            bass: self.bass.load(Relaxed),
            treble: self.treble.load(Relaxed),
            effect: self.effect.load(Relaxed),
        }
    }

    /// Ersetzt den ganzen Klang auf einmal.
    pub fn set(&self, sound: Sound) {
        let new = Self::load(sound).save();
        self.percent.store(new.percent, Relaxed);
        self.bass.store(new.bass, Relaxed);
        self.treble.store(new.treble, Relaxed);
        self.effect.store(new.effect, Relaxed);
    }

    pub fn percent(&self) -> u32 {
        self.percent.load(Relaxed)
    }

    /// Gewählte Stufen von Bass, Höhen und Effekt.
    pub fn names(&self) -> [&'static str; 3] {
        self.save().names()
    }

    /// Ändert den Klang und beschreibt den neuen Stand.
    pub fn adjust(&self, command: &str, value: &str) -> String {
        let percent = self.percent.load(Relaxed);
        let set = |n: u32| self.percent.store(n.min(MAX_VOLUME), Relaxed);
        match command {
            "volume" => set(value.parse().unwrap_or(percent)),
            "louder" => set(percent + 10),
            "quieter" => set(percent.saturating_sub(10)),
            "bass" => choose(&self.bass, &LEVELS, value),
            "treble" => choose(&self.treble, &LEVELS, value),
            _ => choose(&self.effect, &EFFECTS, value),
        }
        self.describe()
    }

    pub fn describe(&self) -> String {
        let s = self.save();
        let mut text = say!(
            "🔊 {} % · Bass {}" | "🔊 {} % · Bass {}",
            s.percent,
            tr(LEVELS[s.bass].0)
        );
        if s.treble > 0 {
            text.push_str(&say!(
                " · Höhen {}" | " · Treble {}",
                tr(LEVELS[s.treble].0)
            ));
        }
        if s.effect > 0 {
            text.push_str(&say!(
                " · Effekt {}" | " · Effect {}",
                tr(EFFECTS[s.effect].0)
            ));
        }
        text
    }

    /// Lautstärke für songbird. Genau 1.0 bedeutet dort: Pakete unverändert senden.
    /// Mit Effekt muss der Ton durch den Decoder, deshalb ein unhörbar kleinerer Wert.
    pub fn gain(&self) -> f32 {
        self.playback_gain(false)
    }

    pub(super) fn playback_gain(&self, running: bool) -> f32 {
        let s = self.save();
        let gain = s.percent as f32 / 100.0;
        if (running || s.bass + s.treble + s.effect > 0) && gain == 1.0 {
            return 1.0 - 2.0 * f32::EPSILON;
        }
        gain
    }
}

/// Kuhschwanzfilter: hebt alles unter oder über einer Frequenz an.
#[derive(Default)]
struct Shelf {
    /// b0, b1, b2, a1, a2
    shape: [f32; 5],
    /// Zwei Speicherwerte je Kanal.
    state: Vec<[f32; 2]>,
}

impl Shelf {
    fn tune(&mut self, high: bool, hz: f32, db: f32, rate: u32) {
        let a = 10f32.powf(db / 40.0);
        let (sin, cos) = (2.0 * PI * hz / rate as f32).sin_cos();
        // Der hohe Filter ist der tiefe mit umgekehrtem Vorzeichen des Kosinus.
        let sign = if high { -1.0 } else { 1.0 };
        let cos = cos * sign;
        let slope = 2.0 * a.sqrt() * sin / SQRT_2;
        let (up, down) = (a + 1.0, a - 1.0);
        let a0 = up + down * cos + slope;
        self.shape = [
            a * (up - down * cos + slope) / a0,
            sign * 2.0 * a * (down - up * cos) / a0,
            a * (up - down * cos - slope) / a0,
            sign * -2.0 * (down + up * cos) / a0,
            (up + down * cos - slope) / a0,
        ];
    }

    fn apply(&mut self, channel: usize, x: f32) -> f32 {
        let [b0, b1, b2, a1, a2] = self.shape;
        let state = &mut self.state[channel];
        let y = b0 * x + state[0];
        state[0] = b1 * x - a1 * y + state[1];
        state[1] = b2 * x - a2 * y;
        y
    }
}

/// Alle Effekte eines Titels, mit weicher Begrenzung gegen Übersteuern.
struct Chain {
    effects: Arc<Effects>,
    current: Sound,
    rate: u32,
    bass: Shelf,
    treble: Shelf,
    headroom: f32,
    /// Stand der Drehung bei 8D, 0 bis 1.
    turn: f32,
}

impl Chain {
    fn new(effects: Arc<Effects>) -> Self {
        Self {
            effects,
            current: Sound::default(),
            rate: 0,
            bass: Shelf::default(),
            treble: Shelf::default(),
            headroom: 1.0,
            turn: 0.0,
        }
    }

    /// Übernimmt die aktuellen Einstellungen. `false`: Es ist nichts zu tun.
    fn prepare(&mut self, rate: u32, channels: usize) -> bool {
        let now = self.effects.save();
        if (now, rate) != (self.current, self.rate) {
            (self.current, self.rate) = (now, rate);
            let (low, high) = (LEVELS[now.bass].1, LEVELS[now.treble].1);
            self.bass.tune(false, BASS_HZ, low, rate);
            self.treble
                .tune(true, TREBLE_HZ.min(rate as f32 / 4.0), high, rate);
            self.headroom = 10f32.powf(-low.max(high) / 40.0);
        }
        self.bass.state.resize(channels, [0.0; 2]);
        self.treble.state.resize(channels, [0.0; 2]);
        now.bass + now.treble + now.effect > 0
    }

    fn reset(&mut self) {
        self.bass.state.clear();
        self.treble.state.clear();
    }

    fn speed(&self) -> usize {
        EFFECTS[self.current.effect].1
    }

    /// Ein Zeitpunkt mit einem Wert je Kanal.
    fn apply(&mut self, frame: &mut [f32]) {
        for (channel, x) in frame.iter_mut().enumerate() {
            *x *= self.headroom;
            if self.current.bass > 0 {
                *x = self.bass.apply(channel, *x);
            }
            if self.current.treble > 0 {
                *x = self.treble.apply(channel, *x);
            }
        }
        if let (ROTATING, [left, right]) = (self.current.effect, &mut *frame) {
            self.turn = (self.turn + 1.0 / (ROTATION_SECONDS * self.rate as f32)).fract();
            let angle = (1.0 + 0.85 * (2.0 * PI * self.turn).sin()) * PI / 4.0;
            // Ein Teil der Gegenseite bleibt hörbar, sonst fehlen Instrumente.
            let mid = (*left + *right) / 2.0;
            *left = (0.6 * *left + 0.4 * mid) * SQRT_2 * angle.cos();
            *right = (0.6 * *right + 0.4 * mid) * SQRT_2 * angle.sin();
        }
        for x in frame {
            let size = x.abs();
            if size > 0.8 {
                *x = x.signum() * (0.8 + 0.2 * ((size - 0.8) / 0.2).tanh());
            }
        }
    }
}

/// Spielt schneller oder langsamer ab, indem zwischen den Werten interpoliert wird.
/// songbird rechnet Abtastraten nur einmal je Titel um, deshalb passiert das hier.
#[derive(Default)]
struct Tempo {
    /// Je Kanal die letzten drei Werte des vorigen Pakets und die neuen.
    input: Vec<Vec<f32>>,
    /// Hundertstel eines Abtastschritts, über Paketgrenzen hinweg.
    position: usize,
}

impl Tempo {
    fn reset(&mut self) {
        self.input.clear();
        self.position = 0;
    }

    /// Nimmt ein Paket auf und liefert, wie viele Werte `read` ausgibt.
    fn feed(&mut self, planes: &[&[f32]], speed: usize) -> usize {
        self.input.resize_with(planes.len(), Vec::new);
        for (input, plane) in self.input.iter_mut().zip(planes) {
            if input.is_empty() {
                input.resize(3, plane.first().copied().unwrap_or_default());
            }
            input.extend_from_slice(plane);
        }
        let new = self.input.first().map_or(0, |i| i.len() - 3);
        (new * 100).saturating_sub(self.position).div_ceil(speed)
    }

    /// Kubische Interpolation nach Hermite zwischen dem zweiten und dritten Wert.
    fn read(&self, channel: usize, index: usize, speed: usize) -> f32 {
        let at = self.position + index * speed;
        let start = at / 100;
        let t = (at % 100) as f32 / 100.0;
        let [a, b, c, d] = std::array::from_fn(|i| self.input[channel][start + i]);
        let c1 = 0.5 * (c - a);
        let c2 = a - 2.5 * b + 2.0 * c - 0.5 * d;
        let c3 = 0.5 * (d - a) + 1.5 * (b - c);
        ((c3 * t + c2) * t + c1) * t + b
    }

    /// Verwirft, was die `count` ausgegebenen Werte verbraucht haben.
    fn finish(&mut self, count: usize, speed: usize) {
        let new = self.input.first().map_or(0, |i| i.len() - 3);
        self.position = self.position + count * speed - new * 100;
        for input in &mut self.input {
            input.drain(..new);
        }
    }
}

/// Decoder, der die Effekte auf den dekodierten Ton legt.
struct Boosted {
    inner: Box<dyn Decoder>,
    chain: Chain,
    tempo: Tempo,
    /// Gefilterter Ton im Tempo der Quelle.
    filtered: Option<AudioBuffer<f32>>,
    /// Fertiger Ton. `None`: Der innere Decoder gilt.
    out: Option<AudioBuffer<f32>>,
}

/// Leerer Puffer, möglichst der bisherige.
fn buffer(
    old: Option<AudioBuffer<f32>>,
    frames: usize,
    source: &AudioBufferRef<'_>,
) -> AudioBuffer<f32> {
    let mut buffer = old
        .filter(|o| o.spec() == source.spec() && o.capacity() >= frames)
        .unwrap_or_else(|| AudioBuffer::new(frames as u64, *source.spec()));
    buffer.clear();
    buffer
}

impl Decoder for Boosted {
    fn try_new(_: &CodecParameters, _: &DecoderOptions) -> SymphResult<Self> {
        symphonia::core::errors::unsupported_error("nur als Hülle")
    }

    fn supported_codecs() -> &'static [CodecDescriptor] {
        &[]
    }

    fn reset(&mut self) {
        self.inner.reset();
        self.chain.reset();
        self.tempo.reset();
    }

    fn codec_params(&self) -> &CodecParameters {
        self.inner.codec_params()
    }

    fn decode(&mut self, packet: &Packet) -> SymphResult<AudioBufferRef<'_>> {
        if let Err(e) = self.inner.decode(packet) {
            self.out = None;
            return Err(e);
        }
        let source = self.inner.last_decoded();
        let channels = source.spec().channels.count();
        let active = self.chain.prepare(source.spec().rate, channels);
        // Nach einem Tempowechsel auch bei 100 % die letzten Werte und die
        // genaue Leseposition behalten. Nur Spulen setzt sie zurück.
        let in_tempo = !self.tempo.input.is_empty();
        if !active && !in_tempo {
            self.out = None;
            return Ok(source);
        }
        // Symphonia 0.5 berechnet auch den Zielkanal mit der Kapazität der
        // Quelle. Im größeren Slowed-Puffer läge der rechte Kanal versetzt.
        let scratch = self
            .filtered
            .take()
            .filter(|b| b.capacity() == source.capacity());
        let mut filtered = buffer(scratch, source.capacity(), &source);
        source.convert(&mut filtered);
        if active {
            let count = filtered.frames();
            let mut frame = vec![0.0; channels];
            let mut planes = filtered.planes_mut();
            for i in 0..count {
                let planes = planes.planes();
                for (x, plane) in frame.iter_mut().zip(planes.iter()) {
                    *x = plane[i];
                }
                self.chain.apply(&mut frame);
                for (x, plane) in frame.iter().zip(planes.iter_mut()) {
                    plane[i] = *x;
                }
            }
        }
        let speed = self.chain.speed();
        if speed == 100 && !in_tempo {
            self.filtered = self.out.replace(filtered);
            return Ok(self.last_decoded());
        }
        let count = self.tempo.feed(filtered.planes().planes(), speed);
        let room = (source.capacity() * 100).div_ceil(speed);
        let mut out = buffer(self.out.take(), room.max(count), &source);
        out.render_reserved(Some(count));
        for channel in 0..channels {
            for (i, x) in out.chan_mut(channel).iter_mut().enumerate() {
                *x = self.tempo.read(channel, i, speed);
            }
        }
        self.tempo.finish(count, speed);
        self.filtered = Some(filtered);
        self.out = Some(out);
        Ok(self.last_decoded())
    }

    fn finalize(&mut self) -> FinalizeResult {
        self.inner.finalize()
    }

    fn last_decoded(&self) -> AudioBufferRef<'_> {
        match &self.out {
            Some(out) => AudioBufferRef::F32(Cow::Borrowed(out)),
            None => self.inner.last_decoded(),
        }
    }
}

/// Merkt sich die Stelle im Titel, auch wenn songbird Pakete ungelesen weiterreicht.
struct Tracked {
    inner: Box<dyn FormatReader>,
    track: u32,
    base: Option<TimeBase>,
    position: Arc<AtomicU64>,
}

impl FormatReader for Tracked {
    fn try_new(_: MediaSourceStream, _: &FormatOptions) -> SymphResult<Self> {
        symphonia::core::errors::unsupported_error("nur als Hülle")
    }

    fn cues(&self) -> &[Cue] {
        self.inner.cues()
    }

    fn metadata(&mut self) -> Metadata<'_> {
        self.inner.metadata()
    }

    fn seek(&mut self, mode: SeekMode, to: SeekTo) -> SymphResult<SeekedTo> {
        self.inner.seek(mode, to)
    }

    fn tracks(&self) -> &[Track] {
        self.inner.tracks()
    }

    fn default_track(&self) -> Option<&Track> {
        self.inner.default_track()
    }

    fn next_packet(&mut self) -> SymphResult<Packet> {
        let packet = self.inner.next_packet()?;
        if let Some(base) = self.base.filter(|_| packet.track_id() == self.track) {
            let ms = duration(base, packet.ts()).as_millis();
            self.position.store(ms as u64, Relaxed);
        }
        Ok(packet)
    }

    fn into_inner(self: Box<Self>) -> MediaSourceStream {
        self.inner.into_inner()
    }
}

fn duration(base: TimeBase, stamp: u64) -> Duration {
    let time = base.calc_time(stamp);
    Duration::from_secs(time.seconds) + Duration::from_secs_f64(time.frac)
}

/// Was abgespielt werden soll. Streams beginnen erst, wenn sie an der Reihe sind.
#[derive(Clone)]
pub(super) enum Audio {
    File(PathBuf),
    Live(Box<Live>),
    Http(Client, Url),
}

/// Abspielbereiter Ton. Streams haben keine Länge.
pub(super) struct Playable {
    pub input: Input,
    pub length: Option<Duration>,
    /// Stelle im Titel in Millisekunden.
    pub position: Arc<AtomicU64>,
}

impl Audio {
    pub async fn prepare(self, effects: &Arc<Effects>) -> Result<Playable, String> {
        let source = match self {
            Self::File(path) => return file(path, effects).await,
            Self::Live(live) => Source::Live(*live),
            Self::Http(client, url) => Source::Http(client, url),
        };
        let effects = effects.clone();
        Ok(Playable {
            input: Input::Lazy(Box::new(Stream { source, effects })),
            length: None,
            position: Arc::default(),
        })
    }
}

async fn file(path: PathBuf, effects: &Arc<Effects>) -> Result<Playable, String> {
    let error = tr("Diese Datei ist nicht abspielbar.");
    let input = Input::from(File::new(path))
        .make_playable_async(get_codec_registry(), get_probe())
        .await
        .map_err(|_| error)?;
    let Input::Live(LiveInput::Parsed(mut parsed), origin) = input else {
        return Err(error.into());
    };
    let track = parsed.track_id;
    let params = parsed.decoder.codec_params();
    let info = parsed.format.tracks().iter().find(|t| t.id == track);
    let info = info.map_or(params, |t| &t.codec_params);
    let rate = info.sample_rate.map(|rate| TimeBase::new(1, rate));
    let base = info.time_base.or(rate);
    let length = base.zip(info.n_frames).map(|(b, n)| duration(b, n));
    let position = Arc::<AtomicU64>::default();
    parsed.format = Box::new(Tracked {
        inner: parsed.format,
        track,
        base,
        position: position.clone(),
    });
    parsed.decoder = Box::new(Boosted {
        inner: parsed.decoder,
        chain: Chain::new(effects.clone()),
        tempo: Tempo::default(),
        filtered: None,
        out: None,
    });
    Ok(Playable {
        input: Input::Live(LiveInput::Parsed(parsed), origin),
        length,
        position,
    })
}

enum Source {
    Live(Live),
    Http(Client, Url),
}

struct Stream {
    source: Source,
    effects: Arc<Effects>,
}

/// Ton aus FFmpeg. Beim Verwerfen enden Prozesse und Übertragung.
pub(super) struct Pipe {
    pub out: ChildStdout,
    pub processes: Vec<Child>,
    pub task: AbortHandle,
    /// Bleibt liegen, solange yt-dlp läuft.
    pub _jar: Option<Jar>,
}

impl Drop for Pipe {
    fn drop(&mut self) {
        self.task.abort();
        for process in &mut self.processes {
            let _ = process.start_kill();
        }
    }
}

/// FFmpeg, das beliebigen Ton von `media` in rohes PCM umwandelt.
pub(super) fn decode(media: Stdio) -> std::io::Result<(Child, ChildStdout)> {
    let mut cmd = search::ffmpeg_command("pipe");
    cmd.args(["pipe:0", "-map", "0:a:0", "-vn", "-ac", "2"])
        .args(["-ar", "48000", "-f", "f32le", "pipe:1"])
        .stdin(media)
        .stdout(Stdio::piped());
    let mut child = cmd.spawn()?;
    let out = child.stdout.take();
    let out = out.ok_or_else(|| std::io::Error::other("kein Datenstrom"))?;
    Ok((child, out))
}

async fn http(client: &Client, url: &Url) -> Result<Pipe, AudioStreamError> {
    let failed = |e: reqwest::Error| AudioStreamError::Fail(e.into());
    let response = client.get(url.clone()).send().await.map_err(failed)?;
    let mut response = response.error_for_status().map_err(failed)?;
    let io = |e: std::io::Error| AudioStreamError::Fail(e.into());
    let (mut child, out) = decode(Stdio::piped()).map_err(io)?;
    let mut stdin = child.stdin.take().ok_or(AudioStreamError::Unsupported)?;
    let task = tokio::spawn(async move {
        while let Ok(Some(chunk)) = response.chunk().await {
            if stdin.write_all(&chunk).await.is_err() {
                break;
            }
        }
    });
    Ok(Pipe {
        out,
        processes: vec![child],
        task: task.abort_handle(),
        _jar: None,
    })
}

type Media = AudioStream<Box<dyn MediaSource>>;

#[async_trait]
impl Compose for Stream {
    fn create(&mut self) -> Result<Media, AudioStreamError> {
        Err(AudioStreamError::Unsupported)
    }

    async fn create_async(&mut self) -> Result<Media, AudioStreamError> {
        let pipe = match &self.source {
            Source::Live(live) => live
                .start()
                .await
                .map_err(|e| AudioStreamError::Fail(e.into()))?,
            Source::Http(client, url) => match http(client, url).await {
                // Ohne FFmpeg spielt songbird die gängigen Formate selbst, nur ohne Bass.
                Err(AudioStreamError::Fail(e))
                    if e.downcast_ref::<std::io::Error>()
                        .is_some_and(|e| e.kind() == ErrorKind::NotFound) =>
                {
                    let mut plain = HttpRequest::new(client.clone(), url.to_string());
                    return plain.create_async().await;
                }
                pipe => pipe?,
            },
        };
        let source = AsyncReadOnlySource::new(Pcm::new(pipe, self.effects.clone()));
        let stream = AsyncAdapterStream::new(Box::new(source), 256 * 1024);
        Ok(AudioStream {
            input: Box::new(RawAdapter::new(stream, RATE, 2)),
        })
    }

    fn should_create_async(&self) -> bool {
        true
    }
}

/// Legt die Effekte auf rohes Stereo-PCM. Das Tempo bleibt: Ein Livestream kann nicht
/// schneller laufen als die Zeit.
struct Pcm {
    pipe: Pipe,
    chain: Chain,
    buf: Vec<u8>,
    /// Fertig gefilterte Bytes in `buf`; danach folgt höchstens ein angebrochener Zeitpunkt.
    done: std::ops::Range<usize>,
    filled: usize,
}

impl Pcm {
    fn new(pipe: Pipe, effects: Arc<Effects>) -> Self {
        Self {
            pipe,
            chain: Chain::new(effects),
            buf: vec![0; 16 * 1024],
            done: 0..0,
            filled: 0,
        }
    }
}

/// Filtert alle vollständigen Zeitpunkte und liefert deren Länge.
fn boost(chain: &mut Chain, bytes: &mut [u8]) -> usize {
    let whole = bytes.len() / FRAME * FRAME;
    if chain.prepare(RATE, 2) {
        for bytes in bytes[..whole].as_chunks_mut::<FRAME>().0 {
            let samples = bytes.as_chunks_mut::<4>().0;
            let mut frame = [0.0; 2];
            for (x, sample) in frame.iter_mut().zip(&*samples) {
                *x = f32::from_le_bytes(*sample);
            }
            chain.apply(&mut frame);
            for (x, sample) in frame.iter().zip(samples) {
                *sample = x.to_le_bytes();
            }
        }
    }
    whole
}

impl AsyncRead for Pcm {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let this = &mut *self;
        while this.done.is_empty() {
            this.buf.copy_within(this.done.end..this.filled, 0);
            this.filled -= this.done.end;
            this.done = 0..0;
            let mut chunk = ReadBuf::new(&mut this.buf[this.filled..]);
            ready!(Pin::new(&mut this.pipe.out).poll_read(cx, &mut chunk))?;
            let n = chunk.filled().len();
            if n == 0 {
                return Poll::Ready(Ok(()));
            }
            this.filled += n;
            this.done = 0..boost(&mut this.chain, &mut this.buf[..this.filled]);
        }
        let n = this.done.len().min(buf.remaining());
        buf.put_slice(&this.buf[this.done.start..][..n]);
        this.done.start += n;
        Poll::Ready(Ok(()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(settings: &[(&str, &str)]) -> Arc<Effects> {
        let effects = Arc::new(Effects::default());
        for (command, value) in settings {
            effects.adjust(command, value);
        }
        effects
    }

    /// Verstärkung eines Tons in Dezibel, gemessen nach dem Einschwingen.
    fn response(command: &str, level: &str, hz: f32) -> f32 {
        let mut chain = Chain::new(with(&[(command, level)]));
        let on = chain.prepare(RATE, 1);
        let mut peak = 0f32;
        for i in 0..RATE {
            let mut x = [0.1 * (2.0 * PI * hz * i as f32 / RATE as f32).sin()];
            if on {
                chain.apply(&mut x);
            }
            if i > RATE / 2 {
                peak = peak.max(x[0].abs());
            }
        }
        20.0 * (peak / 0.1).log10()
    }

    #[test]
    fn bass_and_treble_lift_only_their_range() {
        assert!(response("bass", "aus", 40.0).abs() < 0.1);
        for (name, db) in &LEVELS[1..] {
            let bass = response("bass", name, 30.0) - response("bass", name, 5000.0);
            assert!((bass - db).abs() < 1.0, "Bass {name}: {bass}");
            let treble = response("treble", name, 18_000.0) - response("treble", name, 200.0);
            assert!((treble - db).abs() < 1.0, "Höhen {name}: {treble}");
        }
    }

    #[test]
    fn loud_input_never_clips() {
        let mut chain = Chain::new(with(&[
            ("bass", "stark"),
            ("treble", "stark"),
            ("effect", "8d"),
        ]));
        chain.prepare(RATE, 2);
        for i in 0..RATE * 10 {
            let x = (2.0 * PI * 50.0 * i as f32 / RATE as f32).sin();
            let mut frame = [x, x];
            chain.apply(&mut frame);
            assert!(frame.iter().all(|x| x.abs() <= 1.0));
        }
    }

    #[test]
    fn rotation_moves_between_the_ears() {
        let mut chain = Chain::new(with(&[("effect", "8d")]));
        assert!(chain.prepare(RATE, 2));
        let mut ratios = vec![];
        for _ in 0..(RATE as f32 * ROTATION_SECONDS) as u32 {
            let mut frame = [0.5, 0.5];
            chain.apply(&mut frame);
            ratios.push(frame[0] / frame[1]);
        }
        let most = ratios.iter().copied().fold(0f32, f32::max);
        let least = ratios.iter().copied().fold(f32::MAX, f32::min);
        assert!(most > 3.0 && least < 0.33, "{least} bis {most}");
    }

    #[test]
    fn tempo_changes_length_and_pitch_without_clicks() {
        for speed in [125, 85] {
            let mut tempo = Tempo::default();
            let mut out: Vec<f32> = vec![];
            for packet in 0..50 {
                let plane: Vec<f32> = (0..960)
                    .map(|i| (2.0 * PI * 440.0 * (packet * 960 + i) as f32 / RATE as f32).sin())
                    .collect();
                let count = tempo.feed(&[&plane], speed);
                out.extend((0..count).map(|i| tempo.read(0, i, speed)));
                tempo.finish(count, speed);
            }
            let speed = speed as f64 / 100.0;
            assert!((out.len() as f64 - 48_000.0 / speed).abs() < 2.0);
            // Drei Werte Vorlauf, danach ein durchgehender Ton in neuer Höhe.
            for (i, x) in out.iter().enumerate().skip(8) {
                let source = i as f64 * speed - 2.0;
                let want = (2.0 * std::f64::consts::PI * 440.0 * source / 48_000.0).sin();
                assert!((f64::from(*x) - want).abs() < 0.01, "{speed} {i}");
            }
        }
    }

    #[test]
    fn settings_are_bounded_and_original_only_without_effects() {
        let e = Effects::default();
        assert_eq!(e.gain(), 1.0);
        e.adjust("louder", "");
        assert_eq!(e.adjust("volume", ""), "🔊 110 % · Bass aus");
        e.adjust("volume", "900");
        assert_eq!(e.gain(), 2.0);
        e.adjust("volume", "5");
        e.adjust("quieter", "");
        assert_eq!(e.gain(), 0.0);
        e.adjust("volume", "100");
        for command in ["bass", "treble", "effect"] {
            e.adjust(command, "");
            assert!(e.gain() < 1.0 && e.gain() > 0.99, "{command}");
            let json = serde_json::to_string(&e.save()).unwrap();
            let loaded = Effects::load(serde_json::from_str(&json).unwrap());
            assert_eq!(loaded.save(), e.save());
            e.adjust(command, "aus");
            assert_eq!(e.gain(), 1.0, "{command}");
            assert!((e.playback_gain(true) - 1.0).abs() > f32::EPSILON);
        }
        // Eine von Hand geänderte Datei darf nichts zum Absturz bringen.
        let wild = r#"{"percent":9999,"bass":77,"treble":5,"effect":9}"#;
        Effects::load(serde_json::from_str(wild).unwrap()).describe();
    }

    #[test]
    fn partial_frames_wait_for_the_rest() {
        let mut chain = Chain::new(with(&[("bass", "leicht")]));
        assert_eq!(boost(&mut chain, &mut [0; 21]), 16);
        assert_eq!(boost(&mut chain, &mut [0; 7]), 0);
    }

    /// Eine Sekunde Ton mit 40 Hz.
    fn wav() -> PathBuf {
        let len = 48_000u32 * 4;
        let mut wav = b"RIFF".to_vec();
        wav.extend((36 + len).to_le_bytes());
        wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
        wav.extend(48_000u32.to_le_bytes());
        wav.extend(192_000u32.to_le_bytes());
        wav.extend(b"\x04\0\x10\0data");
        wav.extend(len.to_le_bytes());
        for i in 0..48_000 {
            let x = (2.0 * PI * 40.0 * i as f32 / 48_000.0).sin() * 3000.0;
            wav.extend((x as i16).to_le_bytes());
            wav.extend((x as i16).to_le_bytes());
        }
        let path = std::env::temp_dir().join(format!("{}.wav", uuid::Uuid::new_v4()));
        std::fs::write(&path, wav).unwrap();
        path
    }

    #[tokio::test]
    async fn changing_tempo_keeps_stereo_channels_aligned() {
        check_switches(wav(), 0.00001).await;
    }

    #[tokio::test]
    #[ignore = "braucht FFmpeg mit libopus"]
    async fn changing_tempo_on_ffmpeg_opus() {
        let source = wav();
        let opus = source.with_extension("ogg");
        search::transcode(&source, &opus).await.unwrap();
        std::fs::remove_file(source).unwrap();
        // Die verlustbehaftete Kodierung darf kleine Abweichungen erzeugen.
        check_switches(opus, 0.002).await;
    }

    async fn check_switches(path: PathBuf, tolerance: f32) {
        // Beide Kanäle der Testdatei enthalten genau denselben Ton. Nach Slowed
        // ist der Ausgabepuffer größer als der Puffer des Quelldecoders.
        let effects = Arc::new(Effects::default());
        let ready = file(path.clone(), &effects).await.unwrap();
        let Input::Live(LiveInput::Parsed(mut parsed), _) = ready.input else {
            panic!("nicht abspielbar");
        };
        let mut packets = 0;
        let mut worst = 0.0_f32;
        let mut jump = 0.0_f32;
        let mut last: Option<f32> = None;
        let mut peak = 0.0_f32;
        let switches = [
            "slowed",
            "8d",
            "nightcore",
            "nightcore",
            "aus",
            "slowed",
            "aus",
        ];
        while let Ok(packet) = parsed.format.next_packet() {
            let effect = switches[packets % switches.len()];
            effects.adjust("effect", effect);
            let decoded = parsed.decoder.decode(&packet).unwrap();
            let mut out = decoded.make_equivalent::<f32>();
            decoded.convert(&mut out);
            let (left, right) = (out.chan(0), out.chan(1));
            // Nur 8D verschiebt die Lautstärke absichtlich zwischen den Ohren.
            // Die ersten Werte können noch aus dem vorigen Paket stammen.
            if effect != "8d" {
                for (&l, &r) in left.iter().zip(right).skip(4) {
                    worst = worst.max((l - r).abs());
                    peak = peak.max(l.abs());
                }
                if let Some(previous) = last {
                    jump = jump.max((left[0] - previous).abs());
                }
                last = left.last().copied();
            } else {
                last = None;
            }
            packets += 1;
        }
        drop(parsed);
        std::fs::remove_file(path).unwrap();
        assert!(packets > 20);
        assert!(peak > 0.07, "Testton fehlt");
        assert!(worst < tolerance, "Kanalversatz {worst}");
        assert!(jump < 0.002, "Sprung beim Umschalten {jump}");
    }

    #[tokio::test]
    async fn running_track_follows_the_settings() {
        let path = wav();
        let effects = Arc::new(Effects::default());
        let ready = file(path.clone(), &effects).await.unwrap();
        assert_eq!(ready.length, Some(Duration::from_secs(1)));
        let Input::Live(LiveInput::Parsed(mut parsed), _) = ready.input else {
            panic!("nicht abspielbar");
        };
        let mut peaks = vec![];
        while let Ok(packet) = parsed.format.next_packet() {
            if peaks.len() == 10 {
                effects.adjust("bass", "stark");
            }
            let frames = parsed.decoder.decode(&packet).unwrap().frames();
            let decoded = parsed.decoder.last_decoded();
            assert_eq!(decoded.frames(), frames);
            let mut out = decoded.make_equivalent::<f32>();
            decoded.convert(&mut out);
            peaks.push(out.chan(1).iter().fold(0f32, |m, x| m.max(x.abs())));
        }
        assert!(peaks.len() > 20, "{}", peaks.len());
        assert!(peaks[peaks.len() - 2] > 1.5 * peaks[5], "{peaks:?}");
        assert!(ready.position.load(Relaxed) > 900);

        // Nach dem Spulen auf Anfang mit doppelt vielen Einstellungen noch einmal.
        effects.adjust("effect", "nightcore");
        let to = SeekTo::Time {
            time: Default::default(),
            track_id: None,
        };
        parsed.format.seek(SeekMode::Accurate, to).unwrap();
        parsed.decoder.reset();
        let mut frames = 0;
        while let Ok(packet) = parsed.format.next_packet() {
            frames += parsed.decoder.decode(&packet).unwrap().frames();
        }
        assert!((frames as f64 - 38_400.0).abs() < 3.0, "{frames}");
        drop(parsed);
        std::fs::remove_file(path).unwrap();
    }
}
