//! Medien laden, umwandeln und zwischenspeichern.
//!
//! Mit yt-dlp geht jeder öffentliche Link. Ohne yt-dlp lädt Rust nur einzelne Dateien
//! aus freigegebenen HTTPS-Ordnern. Der Betreiber trägt die Ordner in `sources.json` im Musikordner ein, als JSON-Liste
//! von HTTPS-Adressen. Die Datei wird bei jeder Wiedergabe und Suche neu gelesen.

use crate::discord::tr;
mod ytdlp;
pub(crate) use ytdlp::Probe;

pub(super) use ytdlp::{Entry, Live};

use super::{
    audio::{self, Audio},
    cookies::{self, Login, Owner},
    is_public, library, parse_url, search, shorten, upload, url_allowed, PublicDns,
};
use reqwest::{header::CONTENT_TYPE, redirect, Client, ClientBuilder, StatusCode, Url};
use std::{
    collections::VecDeque,
    hash::{DefaultHasher, Hash, Hasher},
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime},
};
use tokio::{
    fs,
    io::AsyncWriteExt,
    sync::{Mutex, Semaphore},
};

/// Cache im Musikordner. Die Suche sieht ihn, solange die Quelle freigegeben ist.
pub(super) const DIR: &str = ".library";
const CONFIG: &str = "sources.json";
const MAX_CONFIG: u64 = 64 * 1024;
const MAX_DOWNLOAD: u64 = 100 * 1024 * 1024;
/// Obergrenze vor einem Download. Dazu kommen höchstens ein Download und eine Ausgabe (256 MiB).
const MAX_CACHE: u64 = 2 * 1024 * 1024 * 1024 - 356 * 1024 * 1024;
const MAX_FILES: usize = 1000;
/// So lange nach der letzten Nutzung bleibt ein Titel liegen, er kann noch in einer Warteschlange sein.
const KEEP: Duration = Duration::from_secs(6 * 60 * 60);
const DOWNLOAD_TIME: Duration = Duration::from_secs(120);
const WAIT: Duration = Duration::from_secs(60);
const MAX_REDIRECTS: usize = 3;
/// Hier liegen Plattforminhalte, keine eigenen Dateien.
const PLATFORM_MEDIA: &[&str] = &["googlevideo.com", "scdn.co", "spotifycdn.com"];

static DOWNLOAD: Semaphore = Semaphore::const_new(1);

/// Beginn der Cache-Dateinamen von yt-dlp-Titeln außerhalb der freigegebenen Ordner.
/// Die Ziffer steigt, wenn sich die Aufbereitung ändert und alte Dateien nicht mehr gelten.
const YTDLP: &str = "ytdlp2";

pub(in crate::discord) fn has_ytdlp() -> bool {
    ytdlp::executable().is_some()
}
pub(in crate::discord) async fn ytdlp_version() -> Option<String> {
    ytdlp::version().await
}
/// Gleichzeitige yt-dlp-Downloads. Gleiche Links treffen immer denselben Platz und
/// werden deshalb nur einmal geladen.
static SLOTS: [Mutex<()>; 8] = [const { Mutex::const_new(()) }; 8];

const UNWRITABLE: &str = "Der Musikordner ist nicht beschreibbar.";

fn hash(value: &str) -> String {
    let mut h = DefaultHasher::new();
    value.hash(&mut h);
    format!("{:016x}", h.finish())
}

/// `Url` löst `..` und `%2e%2e` selbst auf. Übrig bleiben Schreibweisen, die erst der
/// Zielserver als Pfadwechsel deuten könnte.
fn safe_path(url: &Url) -> bool {
    let path = url.path().to_ascii_lowercase();
    !["%2f", "%5c", "%00", "%252", "/.."]
        .iter()
        .any(|bad| path.contains(bad))
}

fn plain(url: &Url) -> bool {
    url.username().is_empty() && url.password().is_none() && safe_path(url)
}

pub(crate) fn parse_source(raw: &str) -> Option<Url> {
    let mut url = Url::parse(raw.trim()).ok()?;
    let host = url.host_str()?.trim_end_matches('.').to_owned();
    let platform = PLATFORM_MEDIA
        .iter()
        .any(|p| host == *p || host.strip_suffix(p).is_some_and(|h| h.ends_with('.')));
    if url.scheme() != "https"
        || !url_allowed(&url)
        || !plain(&url)
        || url.query().is_some()
        || url.fragment().is_some()
        || platform
        || library::identify(&url) != Ok(None)
    {
        return None;
    }
    // Immer ganze Ordner: `/musik` darf nicht auch `/musik-privat` freigeben.
    if !url.path().ends_with('/') {
        let path = format!("{}/", url.path());
        url.set_path(&path);
    }
    Some(url)
}

async fn load(root: &Path) -> Vec<Url> {
    let path = root.join(CONFIG);
    match fs::symlink_metadata(&path).await {
        Ok(meta) if meta.is_file() && meta.len() <= MAX_CONFIG => {}
        Err(e) if e.kind() == ErrorKind::NotFound => return vec![],
        _ => {
            tracing::warn!("{CONFIG} ist nicht lesbar oder zu groß");
            return vec![];
        }
    }
    let text = fs::read_to_string(&path).await.unwrap_or_default();
    // Der Windows-Editor kann ein BOM voranstellen.
    let Ok(list) = serde_json::from_str::<Vec<String>>(text.trim_start_matches('\u{feff}')) else {
        tracing::warn!("{CONFIG} muss eine JSON-Liste von HTTPS-Adressen sein");
        return vec![];
    };
    list.iter()
        .enumerate()
        .filter_map(|(i, raw)| {
            let source = parse_source(raw);
            if source.is_none() {
                // Ohne Adresse, sie könnte Zugangsdaten enthalten.
                tracing::warn!("{CONFIG}: Eintrag {} ist keine erlaubte Quelle", i + 1);
            }
            source
        })
        .collect()
}

fn within(source: &Url, url: &Url) -> bool {
    source.scheme() == url.scheme()
        && source.host_str() == url.host_str()
        && source.port_or_known_default() == url.port_or_known_default()
        && url.path().starts_with(source.path())
}

/// Anfang der Cache-Dateinamen aller derzeit freigegebenen Quellen.
pub(super) async fn prefixes(root: &Path) -> Vec<String> {
    let sources = load(root).await;
    let own = sources.iter().map(|s| hash(s.as_str()));
    own.chain([format!("{YTDLP}-")]).collect()
}

/// Dekodierter Dateiname aus der Adresse, ohne Query.
fn filename(url: &Url) -> String {
    let name = url
        .path_segments()
        .and_then(|mut s| s.next_back())
        .unwrap_or_default();
    let mut decoder = url.clone();
    decoder.set_query(Some(&format!(
        "n={}",
        name.replace('+', "%2B").replace('&', "%26")
    )));
    let decoded = decoder.query_pairs().next().map(|(_, v)| v.into_owned());
    decoded.unwrap_or_default()
}

fn cache_name(source: &Url, url: &Url) -> String {
    let mut url = url.clone();
    url.set_fragment(None);
    format!(
        "{}-{}__{}.ogg",
        hash(source.as_str()),
        hash(url.as_str()),
        upload::safe_title(&filename(&url))
    )
}

/// Nur HTTPS zu öffentlichen Adressen.
fn public() -> ClientBuilder {
    Client::builder()
        .dns_resolver(Arc::new(PublicDns))
        .https_only(true)
}

/// Abspielbarer Titel und der Eintrag, der ihn später wiederfindet.
pub(super) struct Titled {
    pub audio: Audio,
    pub title: String,
    pub entry: Entry,
    /// Fehlt, wenn yt-dlp nichts damit zu tun hatte.
    pub login: Option<Login>,
}

const NOTHING: &str = "Unter diesem Link gibt es nichts Abspielbares.";
/// So viele Einträge dürfen in Folge scheitern, etwa private Videos einer Playlist.
const MAX_FAILURES: usize = 10;
const MAX_DEPTH: u8 = 4;

enum Found {
    Track(Titled),
    More(Vec<Entry>),
}

impl Titled {
    /// `title` ist schon für Discord formatiert.
    pub fn new(audio: Audio, title: String, mut entry: Entry) -> Self {
        entry.title = title.replace('`', "");
        Self {
            audio,
            title,
            entry,
            login: None,
        }
    }

    fn with_login(self, login: Option<Login>) -> Self {
        Self { login, ..self }
    }
}

/// Woher ein Titel stammt: Name der Seite, sonst nur ihr Host. Pfad und Query können
/// Zugangsdaten enthalten.
pub(super) fn site(entry: &Entry) -> String {
    if entry.link.starts_with("local://") {
        return "file".into();
    }
    let Some(url) = parse_url(&entry.link) else {
        return String::new();
    };
    match library::identify(&url) {
        _ if library::is_youtube(&url) => "YouTube".into(),
        Ok(Some(library::Item::Spotify(_))) => "Spotify".into(),
        _ => {
            let host = url.host_str().unwrap_or_default();
            host.strip_prefix("www.").unwrap_or(host).to_owned()
        }
    }
}

/// Adresse zum Merken, nur bei Seiten ohne geheime Teile in der Adresse.
pub(super) fn public_link(entry: &Entry) -> Option<String> {
    let url = parse_url(&entry.link)?;
    let item = library::identify(&url).ok().flatten()?;
    Some(item.link())
}

fn track(path: PathBuf, entry: Entry, login: Option<Login>) -> Found {
    let title = shorten(&search::label(&path), 60);
    let track = Titled::new(Audio::File(path), format!("`{title}`"), entry);
    Found::Track(track.with_login(login))
}

/// Lädt einen einzelnen Link für das Soundboard nach `dir`.
pub(super) async fn media(owner: Owner, link: &str, dir: &Path) -> Result<PathBuf, String> {
    let url = parse_url(link).ok_or(tr("Ungültiger Link."))?;
    let link = match library::identify(&url) {
        Ok(Some(library::Item::Youtube(id))) => format!("{}{id}", search::WATCH),
        Ok(Some(_)) => return Err(tr("Spotify-Titel sind geschützt. Nutze eine Datei.").into()),
        Ok(None) => url.into(),
        Err(e) => return Err(e.into()),
    };
    let tool = ytdlp::Tool::find(&library::root(), owner, is_public).ok_or(tr(ytdlp::MISSING))?;
    let media = tool.fetch(&Entry::new(link), dir).await;
    let media = media.map_err(ytdlp::Failure::noted)?.ok_or(tr(NOTHING))?;
    Ok(media.path)
}

/// Suchbefehle von yt-dlp wie `ytsearch5:` oder `scsearch:`.
pub(super) fn is_search(query: &str) -> bool {
    let Some((name, words)) = query.split_once(':') else {
        return false;
    };
    let site = name.split_once("search").map(|(site, _)| site);
    site.is_some_and(|s| !s.is_empty())
        && name.bytes().all(|b| b.is_ascii_alphanumeric())
        && !words.trim().is_empty()
}

/// Fragt YouTube, ob die Anmeldung in einer Ablage noch gilt.
pub(crate) async fn probe(home: &Path) -> Probe {
    ytdlp::probe(&library::root(), home, is_public).await
}

/// Treffer einer YouTube-Suche als Adresse und Titel. `None` ohne yt-dlp.
pub(super) async fn youtube_search(owner: Owner, query: &str, count: usize) -> Option<Vec<Entry>> {
    let tool = ytdlp::Tool::find(&library::root(), owner, is_public)?;
    let search = Entry::new(format!("ytsearch{count}:{query}"));
    let found = tokio::time::timeout(Duration::from_secs(20), tool.list(&search)).await;
    match found {
        Ok(Ok(ytdlp::Listing::Many(entries))) => Some(entries),
        _ => Some(vec![]),
    }
}

pub(super) async fn live_title(owner: Owner, link: &str) -> Result<Option<String>, String> {
    let tool = ytdlp::Tool::find(&library::root(), owner, is_public).ok_or(tr(ytdlp::MISSING))?;
    match tool.list(&Entry::new(link)).await {
        Ok(ytdlp::Listing::Single { title, live: true }) => Ok(Some(title)),
        Ok(_) => Ok(None),
        Err(e) if e.offline => Ok(None),
        // Diese Frage kommt alle paar Minuten wieder und würde das Protokoll füllen.
        Err(e) => Err(e.shown),
    }
}

/// Derselbe Grund für das Dashboard. Dort steht auch, was gegen eine verlangte Anmeldung
/// hilft. Muss in der Sprache laufen, in der `text` entstand.
pub(super) fn advice(text: String) -> String {
    if let Some(start) = text.strip_suffix(tr(ytdlp::SIGN_IN)) {
        return format!(
            "{start}{} Versuch es später noch einmal. Ein Admin kann unter „Musikquellen verwalten“ Cookies hinterlegen.",
            ytdlp::SIGN_IN
        );
    }
    for reason in [ytdlp::AGE, ytdlp::MEMBERS] {
        if let Some(start) = text.strip_suffix(tr(reason)) {
            return format!("{start}{reason} Dafür braucht der Bot Cookies von einem Konto, das es sehen darf. Ein Admin hinterlegt sie unter „Musikquellen verwalten“.");
        }
    }
    text
}

/// Nächster abspielbarer Titel. Listen werden dabei an ihrer Stelle entfaltet.
pub(super) async fn next(
    client: &Client,
    owner: Owner,
    pending: &mut VecDeque<Entry>,
) -> Result<Titled, String> {
    let mut error = tr(NOTHING).to_owned();
    let mut failures = 0;
    while let Some(entry) = pending.pop_front() {
        match open(client, owner, &entry).await {
            Ok(Found::Track(track)) => return Ok(track),
            Ok(Found::More(entries)) if entry.depth < MAX_DEPTH => {
                for entry in entries.into_iter().rev() {
                    pending.push_front(entry);
                }
            }
            Ok(Found::More(_)) => {}
            Err(e) => {
                error = e;
                failures += 1;
                if failures >= MAX_FAILURES {
                    pending.clear();
                }
            }
        }
    }
    Err(error)
}

async fn open(client: &Client, owner: Owner, entry: &Entry) -> Result<Found, String> {
    let root = library::root();
    let sources = load(&root).await;
    let mut entry = entry.clone();
    let url = parse_url(&entry.link);
    let tool = ytdlp::Tool::find(&root, owner, is_public);
    // Cookies und geladene Titel müssen aus derselben Ablage kommen.
    let home = match &tool {
        Some(tool) => tool.home.clone(),
        None => owner.home(&root),
    };
    let login = tool.is_some().then(|| owner.login(&root, &home));
    let mut video = false;
    if let Some(url) = &url {
        // Alle Schreibweisen eines Videolinks teilen sich eine Datei.
        if let Ok(Some(library::Item::Youtube(id))) = library::identify(url) {
            entry.link = format!("https://www.youtube.com/watch?v={id}");
            video = true;
        } else if entry.item.is_none() {
            if tool.is_none() {
                if let Some(path) = obtain(&home, &sources, url, public()).await? {
                    return Ok(track(path, entry, None));
                }
            }
            let own = sources.iter().any(|s| within(s, url));
            if !own && (tool.is_none() || streamable(client, url).await) {
                let audio = Audio::Http(client.clone(), url.clone());
                return Ok(Found::Track(Titled::new(audio, super::title(url), entry)));
            }
        }
    }
    let tool = tool.ok_or(tr(ytdlp::MISSING))?;
    let source = url
        .as_ref()
        .and_then(|url| sources.iter().find(|s| within(s, url)));
    if let Some(path) = find(&cache_dir(&home).await?, &stem(source, &entry)).await {
        touch(&path);
        return Ok(track(path, entry, login));
    }

    // Einzelne Videos ohne Umweg laden, sonst zuerst nachsehen, was der Link enthält.
    let direct = video || entry.item.is_some();
    let mut live = None;
    if !direct {
        match tool.list(&entry).await.map_err(ytdlp::Failure::noted)? {
            ytdlp::Listing::Many(entries) => return Ok(Found::More(entries)),
            ytdlp::Listing::Single { title, live: true } => live = Some(title),
            ytdlp::Listing::Single { .. } => {}
        }
    }
    if live.is_none() {
        if let Some(path) = import(&tool, &home, source, &entry).await? {
            return Ok(track(path, entry, login));
        }
        if video {
            let found = tool.list(&entry).await.map_err(ytdlp::Failure::noted)?;
            if let ytdlp::Listing::Single { title, live: true } = found {
                live = Some(title);
            }
        }
    }
    let title = live.ok_or(tr(NOTHING))?.replace(['`', '\n', '\r'], " ");
    let title = format!("🔴 `{}`", shorten(&title, 60));
    let audio = Audio::Live(Box::new(tool.live(entry.link.clone())));
    let live = Titled::new(audio, title, entry).with_login(login);
    Ok(Found::Track(live))
}

/// Radiostreams haben kein Ende und keine Länge. Alles andere wird geladen.
async fn streamable(client: &Client, url: &Url) -> bool {
    let request = client.get(url.clone()).send();
    let Ok(Ok(response)) = tokio::time::timeout(Duration::from_secs(15), request).await else {
        return false;
    };
    let mime = response.headers().get(CONTENT_TYPE);
    let mime = mime.and_then(|v| v.to_str().ok()).unwrap_or_default();
    response.status().is_success()
        && response.content_length().is_none()
        && playable(mime, &filename(url))
}

fn playable(mime: &str, name: &str) -> bool {
    let mime = mime.split(';').next().unwrap_or_default().trim();
    match mime.to_ascii_lowercase().as_str() {
        "audio/mpeg" | "audio/mp3" | "audio/aac" | "audio/aacp" | "audio/ogg" | "audio/flac"
        | "audio/x-flac" | "audio/wav" | "audio/x-wav" | "audio/wave" | "audio/mp4"
        | "audio/m4a" | "audio/x-m4a" | "application/ogg" => true,
        "" | "application/octet-stream" | "binary/octet-stream" => {
            let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
            ext.is_some_and(|e| ["mp3", "ogg", "flac", "wav", "aac", "m4a"].contains(&e.as_str()))
        }
        _ => false,
    }
}

/// Arbeitsordner eines Downloads, verschwindet auch bei einem Abbruch.
pub(super) struct WorkDir(PathBuf);

impl WorkDir {
    pub async fn create(parent: &Path) -> Result<Self, String> {
        let work = Self(parent.join(format!("{}.import", uuid::Uuid::new_v4())));
        fs::create_dir(&work.0).await.map_err(|_| tr(UNWRITABLE))?;
        Ok(work)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for WorkDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

async fn cache_dir(home: &Path) -> Result<PathBuf, String> {
    let dir = home.join(DIR);
    fs::create_dir_all(&dir).await.map_err(|_| tr(UNWRITABLE))?;
    if dir.is_symlink() {
        return Err(tr(UNWRITABLE).into());
    }
    Ok(dir)
}

/// Anfang des Cache-Dateinamens. Den Titel dahinter kennt erst yt-dlp.
fn stem(source: Option<&Url>, entry: &Entry) -> String {
    let mut key = entry.link.clone();
    if let (Some(_), Ok(mut url)) = (source, Url::parse(&key)) {
        url.set_fragment(None);
        key = url.into();
    }
    if let Some(item) = entry.item {
        key.push_str(&format!(" {item}"));
    }
    let owner = source.map_or(YTDLP.into(), |s| hash(s.as_str()));
    format!("{owner}-{}__", hash(&key))
}

/// Lädt den Link mit yt-dlp in den Cache oder nimmt die vorhandene Datei.
/// `None`, wenn es nichts zu laden gibt, z. B. bei einem Livestream.
async fn import(
    tool: &ytdlp::Tool,
    home: &Path,
    source: Option<&Url>,
    entry: &Entry,
) -> Result<Option<PathBuf>, String> {
    let dir = cache_dir(home).await?;
    let stem = stem(source, entry);
    let mut slot = DefaultHasher::new();
    (&dir, &stem).hash(&mut slot);
    let _slot = SLOTS[slot.finish() as usize % SLOTS.len()].lock().await;
    if let Some(hit) = find(&dir, &stem).await {
        touch(&hit);
        return Ok(Some(hit));
    }
    if !prune(&cookies::caches(home), MAX_CACHE, MAX_FILES, KEEP)
        .await
        .map_err(|_| tr(UNWRITABLE))?
    {
        return Err(tr("Musikspeicher voll. Bitte wende dich an den Bot-Betreiber.").into());
    }
    let work = WorkDir::create(&dir).await?;
    let media = tool.fetch(entry, work.path()).await;
    let Some(media) = media.map_err(ytdlp::Failure::noted)? else {
        return Ok(None);
    };
    let name = match source.and(Url::parse(&entry.link).ok()) {
        Some(url) => upload::safe_title(&filename(&url)),
        // `safe_title` schneidet eine Dateiendung ab, Titel haben keine.
        None => upload::safe_title(&format!("{}.x", media.title)),
    };
    let target = dir.join(format!("{stem}{name}.ogg"));
    search::transcode_all(&media.path, &target, media.opus).await?;
    Ok(Some(target))
}

async fn find(dir: &Path, stem: &str) -> Option<PathBuf> {
    let mut entries = fs::read_dir(dir).await.ok()?;
    while let Some(entry) = entries.next_entry().await.ok()? {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(stem)
            && name.ends_with(".ogg")
            && entry.file_type().await.is_ok_and(|t| t.is_file())
        {
            return Some(entry.path());
        }
    }
    None
}

/// Ohne yt-dlp: einzelne Dateien aus freigegebenen Ordnern.
async fn obtain(
    home: &Path,
    sources: &[Url],
    url: &Url,
    builder: ClientBuilder,
) -> Result<Option<PathBuf>, String> {
    let Some(source) = sources.iter().find(|s| within(s, url)) else {
        return Ok(None);
    };
    if !plain(url) {
        return Err(tr("Dieser Link ist in der Musikbibliothek nicht erlaubt.").into());
    }
    let name = filename(url);
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    if !ext.is_some_and(|e| library::EXTENSIONS.contains(&e.as_str())) {
        return Err(tr(
            "Bitte verlinke eine einzelne Audio- oder Videodatei, z. B. MP3, FLAC oder MP4.",
        )
        .into());
    }

    let dir = cache_dir(home).await?;
    let target = dir.join(cache_name(source, url));
    if cached(&target).await {
        return Ok(Some(target));
    }
    let _permit = tokio::time::timeout(WAIT, DOWNLOAD.acquire())
        .await
        .ok()
        .and_then(Result::ok)
        .ok_or(tr(
            "Es wird gerade ein anderer Titel geladen. Versuche es gleich noch einmal.",
        ))?;
    // Während des Wartens kann derselbe Titel fertig geworden sein.
    if cached(&target).await {
        return Ok(Some(target));
    }
    if !prune(&cookies::caches(home), MAX_CACHE, MAX_FILES, KEEP)
        .await
        .map_err(|_| tr(UNWRITABLE))?
    {
        return Err(tr("Musikspeicher voll. Bitte wende dich an den Bot-Betreiber.").into());
    }

    let allowed = sources.to_vec();
    let client = builder
        // Ein Proxy würde die Namensauflösung übernehmen und die Prüfung umgehen.
        .no_proxy()
        .referer(false)
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(30))
        .timeout(DOWNLOAD_TIME)
        .redirect(redirect::Policy::custom(move |attempt| {
            let next = attempt.url();
            if attempt.previous().len() <= MAX_REDIRECTS
                && plain(next)
                && allowed.iter().any(|s| within(s, next))
            {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .build()
        .map_err(|_| tr("Musik ist nicht verfügbar."))?;
    let part = dir.join(format!("{}.import", uuid::Uuid::new_v4()));
    let mut result = download(&client, url, &part, MAX_DOWNLOAD).await;
    if result.is_ok() {
        result = search::transcode(&part, &target).await;
    }
    let _ = fs::remove_file(&part).await;
    result.map(|()| Some(target))
}

async fn cached(path: &Path) -> bool {
    let hit = fs::symlink_metadata(path).await.is_ok_and(|m| m.is_file());
    if hit {
        touch(path);
    }
    hit
}

/// Merkt die Nutzung im Änderungsdatum, danach räumt `prune` auf.
pub(super) fn touch(path: &Path) {
    let file = std::fs::OpenOptions::new().write(true).open(path);
    let _ = file.and_then(|f| f.set_modified(SystemTime::now()));
}

/// Entfernt die am längsten ungenutzten Titel aller Ordner zusammen. `false`, wenn der Platz
/// trotzdem nicht reicht.
async fn prune(
    dirs: &[PathBuf],
    bytes: u64,
    files: usize,
    keep: Duration,
) -> std::io::Result<bool> {
    let mut found = vec![];
    for dir in dirs {
        // Nicht jeder Bereich hat schon etwas geladen.
        let Ok(mut entries) = fs::read_dir(dir).await else {
            continue;
        };
        while let Some(entry) = entries.next_entry().await? {
            // Eine andere Instanz kann die Datei gerade entfernt haben.
            let Ok(meta) = entry.metadata().await else {
                continue;
            };
            let age = meta.modified()?.elapsed().unwrap_or_default();
            if !meta.is_file() {
                // Arbeitsordner, die ein Absturz hinterlassen hat.
                let path = entry.path();
                let work = path.extension().is_some_and(|e| e == "import");
                if meta.is_dir() && age > keep && work {
                    let _ = fs::remove_dir_all(path).await;
                }
                continue;
            }
            found.push((age, meta.len(), entry.path()));
        }
    }
    found.sort_by_key(|f| std::cmp::Reverse(f.0));
    let mut size: u64 = found.iter().map(|f| f.1).sum();
    let mut count = found.len();
    for (age, len, path) in found {
        // Reste abgebrochener Downloads belegen nur Platz.
        let leftover = path
            .extension()
            .is_some_and(|e| e == "part" || e == "import");
        let full = size > bytes || count >= files;
        if age > keep && (leftover || full) && fs::remove_file(path).await.is_ok() {
            size -= len;
            count -= 1;
        }
    }
    Ok(size <= bytes && count < files)
}

async fn download(client: &Client, url: &Url, out: &Path, max: u64) -> Result<(), String> {
    let too_big = || {
        say!(
            "Die Datei ist zu groß (höchstens {} MiB)." | "The file is too big (at most {} MiB).",
            max / 1024 / 1024
        )
    };
    let failed = |e: reqwest::Error| {
        if e.is_timeout() {
            tr("Der Download hat zu lange gedauert.")
        } else {
            tr("Die Datei ist in der Musikbibliothek nicht erreichbar.")
        }
    };
    let mut response = client.get(url.clone()).send().await.map_err(failed)?;
    let status = response.status();
    if status != StatusCode::OK {
        return Err(match status {
            s if s.is_redirection() => tr("Der Link führt aus der Musikbibliothek heraus."),
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
                tr("Die Musikbibliothek verweigert den Zugriff auf diese Datei.")
            }
            StatusCode::NOT_FOUND | StatusCode::GONE => {
                tr("Diese Datei gibt es in der Musikbibliothek nicht.")
            }
            _ => tr("Die Musikbibliothek liefert die Datei gerade nicht aus."),
        }
        .into());
    }
    if response.content_length().is_some_and(|n| n > max) {
        return Err(too_big());
    }
    let mut file = fs::File::create_new(out)
        .await
        .map_err(|_| tr(UNWRITABLE))?;
    let mut size = 0;
    while let Some(chunk) = response.chunk().await.map_err(failed)? {
        size += chunk.len() as u64;
        if size > max {
            return Err(too_big());
        }
        file.write_all(&chunk).await.map_err(|_| tr(UNWRITABLE))?;
    }
    file.flush().await.map_err(|_| tr(UNWRITABLE))?;
    if size == 0 {
        return Err(tr("Die Datei in der Musikbibliothek ist leer.").into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{http::header::LOCATION, routing::get, Router};

    fn url(raw: &str) -> Url {
        Url::parse(raw).unwrap()
    }

    async fn temp() -> PathBuf {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&root).await.unwrap();
        root
    }

    /// Lokaler Server. `obtain` prüft nur gegen die Liste, HTTPS und öffentliche
    /// Adressen erzwingen `parse_source` und der Client aus `resolve`.
    async fn serve(app: Router) -> Url {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = url(&format!("http://{}/m/", listener.local_addr().unwrap()));
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        base
    }

    async fn files(root: &Path) -> usize {
        let mut entries = fs::read_dir(root.join(DIR)).await.unwrap();
        let mut n = 0;
        while entries.next_entry().await.unwrap().is_some() {
            n += 1;
        }
        n
    }

    /// 0,1 Sekunden Stille.
    fn wav() -> Vec<u8> {
        let len = 48_000u32 * 4 / 10;
        let mut wav = b"RIFF".to_vec();
        wav.extend((36 + len).to_le_bytes());
        wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
        wav.extend(48_000u32.to_le_bytes());
        wav.extend(192_000u32.to_le_bytes());
        wav.extend(b"\x04\0\x10\0data");
        wav.extend(len.to_le_bytes());
        wav.resize(wav.len() + len as usize, 0);
        wav
    }

    #[test]
    fn sources_must_be_public_https_folders() {
        for bad in [
            "http://example.com/m/",
            "https://127.0.0.1/m/",
            "https://[::1]/m/",
            "https://192.168.1.1/",
            "https://user:pw@example.com/m/",
            "https://example.com/m/?token=x",
            "https://example.com/m/#x",
            "https://example.com/m/%2e%2e%2fgeheim/",
            "https://www.youtube.com/",
            "https://open.spotify.com/",
            "https://rr1.googlevideo.com/",
            "example.com/m",
            "",
        ] {
            assert!(parse_source(bad).is_none(), "{bad}");
        }
        assert_eq!(
            parse_source("https://example.com/m").unwrap().as_str(),
            "https://example.com/m/"
        );
    }

    #[test]
    fn only_files_below_the_source_match() {
        let source = parse_source("https://example.com/m").unwrap();
        assert!(within(&source, &url("https://example.com:443/m/a/b.mp3")));
        for other in [
            "http://example.com/m/a.mp3",
            "https://example.com:8443/m/a.mp3",
            "https://example.com.evil.org/m/a.mp3",
            "https://example.com/m-privat/a.mp3",
            "https://example.com/m/../a.mp3",
            "https://example.com/m/%2e%2e/a.mp3",
        ] {
            assert!(!within(&source, &url(other)), "{other}");
        }
    }

    #[test]
    fn cache_names_are_safe_and_distinct() {
        let source = parse_source("https://example.com/m").unwrap();
        let a = url("https://example.com/m/B%C3%A4r%20+%20%26%3A%20Lied.mp3?token=geheim#t");
        assert_eq!(filename(&a), "Bär + &: Lied.mp3");
        let name = cache_name(&source, &a);
        assert!(name.ends_with("__Bär   Lied.ogg"), "{name}");
        assert!(!name.contains("geheim"));
        let b = url("https://example.com/m/x/B%C3%A4r%20+%20%26%3A%20Lied.mp3");
        assert_ne!(name, cache_name(&source, &b));
    }

    #[tokio::test]
    async fn config_is_reloaded_and_skips_bad_entries() {
        let root = temp().await;
        assert!(load(&root).await.is_empty());
        let path = root.join(CONFIG);
        fs::write(
            &path,
            "\u{feff}[\"https://a.example/m\", \"http://b.example/\"]",
        )
        .await
        .unwrap();
        assert_eq!(load(&root).await, [url("https://a.example/m/")]);
        for broken in ["{}", "[1]", "kein json"] {
            fs::write(&path, broken).await.unwrap();
            assert!(load(&root).await.is_empty(), "{broken}");
        }
        fs::write(&path, vec![b' '; MAX_CONFIG as usize + 1])
            .await
            .unwrap();
        assert!(load(&root).await.is_empty());
        fs::remove_dir_all(root).await.unwrap();
    }

    #[tokio::test]
    async fn rejected_links_are_never_requested() {
        let root = temp().await;
        // Kein Server: Eine Anfrage ergäbe eine andere Meldung.
        let sources = [url("http://127.0.0.1:9/m/")];
        let get = |raw: &str| {
            let (root, sources, raw) = (root.clone(), sources.clone(), url(raw));
            async move { obtain(&root, &sources, &raw, Client::builder()).await }
        };
        assert_eq!(get("http://127.0.0.1:9/x/a.mp3").await, Ok(None));
        for bad in [
            "http://127.0.0.1:9/m/..%2fa.mp3",
            "http://127.0.0.1:9/m/%252e%252e/a.mp3",
            "http://127.0.0.1:9/m/..;/a.mp3",
            "http://u:p@127.0.0.1:9/m/a.mp3",
        ] {
            assert!(get(bad).await.unwrap_err().contains("nicht erlaubt"));
        }
        for bad in [
            "http://127.0.0.1:9/m/",
            "http://127.0.0.1:9/m/liste.m3u8",
            "http://127.0.0.1:9/m/x?a=b.mp3",
        ] {
            assert!(get(bad).await.unwrap_err().contains("einzelne"));
        }
        fs::remove_dir_all(root).await.unwrap();
    }

    #[tokio::test]
    async fn production_client_blocks_internal_hosts() {
        let root = temp().await;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let source = parse_source(&format!("https://localhost:{port}/m/")).unwrap();
        // Zweiter Fall: `https_only` greift auch, falls HTTP je in die Liste geriete.
        let http = url(&format!("http://127.0.0.1:{port}/m/"));
        for source in [source, http] {
            let link = source.join("a.mp3").unwrap();
            let err = obtain(&root, &[source], &link, public()).await.unwrap_err();
            assert!(err.contains("nicht erreichbar"), "{err}");
        }
        let contact = tokio::time::timeout(Duration::from_millis(100), listener.accept()).await;
        assert!(contact.is_err(), "interne Adresse wurde kontaktiert");
        assert_eq!(files(&root).await, 0);
        fs::remove_dir_all(root).await.unwrap();
    }

    #[tokio::test]
    async fn redirects_and_errors_leave_no_files() {
        let app = Router::new()
            .route("/privat/a.mp3", get(|| async { "geheim" }))
            .route(
                "/m/raus.mp3",
                get(|| async { (StatusCode::FOUND, [(LOCATION, "/privat/a.mp3")]) }),
            )
            .route(
                "/m/kreis.mp3",
                get(|| async { (StatusCode::FOUND, [(LOCATION, "/m/kreis.mp3")]) }),
            )
            .route("/m/zu.mp3", get(|| async { StatusCode::FORBIDDEN }))
            .route("/m/leer.mp3", get(|| async { "" }));
        let base = serve(app).await;
        let root = temp().await;
        for (file, text) in [
            ("raus.mp3", "aus der Musikbibliothek heraus"),
            ("kreis.mp3", "aus der Musikbibliothek heraus"),
            ("zu.mp3", "verweigert"),
            ("fehlt.mp3", "gibt es"),
            ("leer.mp3", "leer"),
        ] {
            let link = base.join(file).unwrap();
            let sources = [base.clone()];
            let err = obtain(&root, &sources, &link, Client::builder())
                .await
                .unwrap_err();
            assert!(err.contains(text), "{file}: {err}");
        }
        assert_eq!(files(&root).await, 0);
        fs::remove_dir_all(root).await.unwrap();
    }

    #[tokio::test]
    async fn downloads_are_bounded() {
        let app = Router::new()
            .route("/m/a.mp3", get(|| async { "12345678" }))
            // Ohne Content-Length zählt nur, was ankommt.
            .route(
                "/m/b.mp3",
                get(|| async {
                    let parts = ["1234", "5678"].map(Ok::<_, std::io::Error>);
                    axum::body::Body::from_stream(futures::stream::iter(parts))
                }),
            );
        let base = serve(app).await;
        let root = temp().await;
        let client = Client::builder().no_proxy().build().unwrap();
        for file in ["a.mp3", "b.mp3"] {
            let link = base.join(file).unwrap();
            let err = download(&client, &link, &root.join("x"), 7)
                .await
                .unwrap_err();
            assert!(err.contains("zu groß"), "{err}");
            let _ = fs::remove_file(root.join("x")).await;
            download(&client, &link, &root.join("y"), 8).await.unwrap();
            assert_eq!(fs::read(root.join("y")).await.unwrap(), b"12345678");
            fs::remove_file(root.join("y")).await.unwrap();
        }
        fs::remove_dir_all(root).await.unwrap();
    }

    #[tokio::test]
    async fn prune_removes_oldest_unused_files() {
        let root = temp().await;
        // Die Grenze gilt für alle Bereiche zusammen, einer ohne Titel stört nicht.
        let other = root.join("b");
        fs::create_dir_all(&other).await.unwrap();
        let dirs = [root.clone(), other, root.join("fehlt")];
        for (name, hours) in [("b/alt.ogg", 9), ("mittel.ogg", 8), ("neu.ogg", 0)] {
            fs::write(root.join(name), b"1234").await.unwrap();
            let file = std::fs::OpenOptions::new()
                .write(true)
                .open(root.join(name))
                .unwrap();
            file.set_modified(SystemTime::now() - Duration::from_secs(hours * 3600))
                .unwrap();
        }
        assert!(prune(&dirs, 12, 4, KEEP).await.unwrap());
        assert!(root.join("b/alt.ogg").exists());
        assert!(prune(&dirs, 8, 4, KEEP).await.unwrap());
        assert!(!root.join("b/alt.ogg").exists());
        assert!(root.join("mittel.ogg").exists());
        // Kürzlich genutzte Titel bleiben, auch wenn der Platz dann nicht reicht.
        assert!(!prune(&dirs, 3, 4, KEEP).await.unwrap());
        assert!(!root.join("mittel.ogg").exists());
        assert!(root.join("neu.ogg").exists());
        fs::remove_dir_all(root).await.unwrap();
    }

    #[tokio::test]
    async fn cached_tracks_play_offline_and_follow_the_allowlist() {
        let root = temp().await;
        let source = parse_source("https://a.example/m").unwrap();
        let link = url("https://a.example/m/Mein%20Lied.flac");
        fs::create_dir_all(root.join(DIR)).await.unwrap();
        let file = root.join(DIR).join(cache_name(&source, &link));
        fs::write(&file, b"x").await.unwrap();
        // Kein Netzwerk: Der Client darf nur HTTPS, die Adresse gibt es nicht.
        let hit = obtain(&root, &[source], &link, Client::builder()).await;
        assert_eq!(hit, Ok(Some(file)));

        let config = root.join(CONFIG);
        fs::write(&config, r#"["https://a.example/m"]"#)
            .await
            .unwrap();
        let hits = search::scan(&root, &root, "mein lied", None, ".uploads-1-2").await;
        assert_eq!(hits.len(), 1);
        assert_eq!(search::label(&hits[0]), "Mein Lied");
        fs::write(&config, "[]").await.unwrap();
        assert!(
            search::scan(&root, &root, "mein lied", None, ".uploads-1-2")
                .await
                .is_empty()
        );
        fs::remove_dir_all(root).await.unwrap();
    }

    #[tokio::test]
    async fn titles_of_one_server_stay_invisible_to_others() {
        let root = temp().await;
        let bot = uuid::Uuid::from_u128(1);
        let line = ".example.org\tTRUE\t/\tTRUE\t1893456000\tA\tPLATZHALTER";
        let own = cookies::scoped(&root, bot, Some(5));
        cookies::save(&own, line).unwrap();
        let entry = Entry::new("https://a.example/lied");
        for (home, title) in [(&own, "Nur Hier"), (&root, "Fuer Alle")] {
            let dir = cache_dir(home).await.unwrap();
            let file = dir.join(format!("{}{title}.ogg", stem(None, &entry)));
            fs::write(file, b"x").await.unwrap();
        }
        for (guild, title) in [(5, "Nur Hier"), (6, "Fuer Alle")] {
            let guild = serenity::all::GuildId::new(guild);
            let home = Owner::new(&bot.to_string(), guild).home(&root);
            let hits = search::scan(&root, &home, "", None, ".uploads-1-2").await;
            let names: Vec<_> = hits.iter().map(|hit| search::label(hit)).collect();
            assert_eq!(names, [title]);
            // Auch mit bekannter Kennung kommt niemand an fremde Dateien.
            let key = search::key(&hits[0]);
            for (home, count) in [(&own, 5), (&root, 6)].map(|(h, g)| (h, g == guild.get())) {
                let hits = search::scan(&root, home, "", Some(&key), ".uploads-1-2").await;
                assert_eq!(hits.len(), usize::from(count));
            }
            // Derselbe Link trifft nur die Datei der eigenen Ablage.
            let dir = cache_dir(&home).await.unwrap();
            let hit = find(&dir, &stem(None, &entry)).await.unwrap();
            assert_eq!(search::label(&hit), title);
        }
        fs::remove_dir_all(root).await.unwrap();
    }

    #[test]
    fn only_decodable_audio_is_streamed() {
        assert!(playable("audio/mpeg", "radio"));
        assert!(playable("Audio/AACP; charset=x", ""));
        assert!(playable("application/octet-stream", "a.MP3"));
        for (mime, name) in [
            ("text/html", "a.mp3"),
            ("audio/mpegurl", "a.m3u8"),
            ("video/mp4", "a.mp4"),
            ("application/octet-stream", "a.mkv"),
            ("", ""),
        ] {
            assert!(!playable(mime, name), "{mime} {name}");
        }
    }

    #[tokio::test]
    #[ignore = "requires yt-dlp and ffmpeg in PATH"]
    async fn yt_dlp_loads_any_link_once() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let requests = Arc::new(AtomicUsize::new(0));
        let counter = requests.clone();
        // Weder Ordner noch Dateiendung sind freigegeben.
        let app = Router::new()
            .route(
                "/seite",
                get(|| async {
                    let html = "<title>Mein Vol. 2 Lied</title><audio src='/ton'></audio>";
                    axum::response::Html(html)
                }),
            )
            .route(
                "/ton",
                get(move || async move {
                    counter.fetch_add(1, Ordering::SeqCst);
                    ([(CONTENT_TYPE, "audio/wav")], wav())
                }),
            );
        let link = Entry::new(serve(app).await.join("/seite").unwrap());
        let root = temp().await;
        let guarded = ytdlp::Tool::find(&root, Owner::default(), is_public).expect("yt-dlp");
        let err = import(&guarded, &root, None, &link).await.unwrap_err();
        assert!(err.contains("yt-dlp"), "{err}");
        assert_eq!(requests.load(Ordering::SeqCst), 0);

        let tool = ytdlp::Tool::find(&root, Owner::default(), |_| true).unwrap();
        // Optionen des Betreibers greifen, seine Datei darf auch die Endung ändern.
        fs::write(root.join("yt-dlp.conf"), "--extract-audio\n")
            .await
            .unwrap();
        let load = || import(&tool, &root, None, &link);
        let (a, b) = tokio::join!(load(), load());
        let path = a.unwrap();
        assert!(path.is_some());
        assert_eq!(b.unwrap(), path);
        let loaded = requests.load(Ordering::SeqCst);
        assert_eq!(load().await.unwrap(), path);
        assert_eq!(requests.load(Ordering::SeqCst), loaded);
        assert_eq!(files(&root).await, 1);
        let hits = search::scan(&root, &root, "vol lied", None, ".uploads-1-2").await;
        assert_eq!(hits.len(), 1);
        fs::remove_dir_all(root).await.unwrap();
    }

    #[tokio::test]
    #[ignore = "braucht Internet, yt-dlp und ffmpeg"]
    async fn youtube_video_is_loaded() {
        let root = temp().await;
        let tool = ytdlp::Tool::find(&root, Owner::default(), is_public).expect("yt-dlp");
        let link = Entry::new("https://www.youtube.com/watch?v=aqz-KE-bpKQ");
        let path = import(&tool, &root, None, &link).await.unwrap().unwrap();
        assert!(search::label(&path).contains("Big Buck Bunny"));
        assert!(fs::metadata(&path).await.unwrap().len() > 1024 * 1024);
        fs::remove_dir_all(root).await.unwrap();
    }

    #[tokio::test]
    #[ignore = "braucht Internet, yt-dlp und ffmpeg"]
    async fn rejected_downloads_are_retried() {
        let root = temp().await;
        let tool = ytdlp::Tool::find(&root, Owner::default(), is_public).expect("yt-dlp");
        for _ in 0..3 {
            let load = ["wRpCE6TDuVc", "tAsdo0zMUyA", "vsq5H_JOnzY", "5-9wqJykyeg"].map(|id| {
                let link = Entry::new(format!("https://www.youtube.com/watch?v={id}"));
                let (tool, root) = (&tool, &root);
                async move { import(tool, root, None, &link).await }
            });
            for result in futures::future::join_all(load).await {
                assert!(result.unwrap().is_some());
            }
            fs::remove_dir_all(root.join(DIR)).await.unwrap();
        }
        fs::remove_dir_all(root).await.unwrap();
    }

    #[tokio::test]
    #[ignore = "braucht Internet und yt-dlp"]
    async fn channels_and_searches_are_listed() {
        let tool =
            ytdlp::Tool::find(&std::env::temp_dir(), Owner::default(), is_public).expect("yt-dlp");
        for (link, least) in [
            ("https://www.youtube.com/@BlenderOfficial/videos", 60),
            ("ytsearch5:big buck bunny", 5),
            ("scsearch3:piano", 3),
        ] {
            let found = tool.list(&Entry::new(link)).await.unwrap();
            let ytdlp::Listing::Many(entries) = found else {
                panic!("{link}: keine Liste");
            };
            assert!(entries.len() >= least, "{link}: {}", entries.len());
            assert!(entries.iter().all(|e| e.item.is_none()), "{link}");
        }
    }

    #[tokio::test]
    #[ignore = "braucht Internet, yt-dlp und ffmpeg"]
    async fn livestream_is_playable() {
        let tool =
            ytdlp::Tool::find(&std::env::temp_dir(), Owner::default(), is_public).expect("yt-dlp");
        // Einzelne Livestreams enden irgendwann, deshalb einen laufenden suchen.
        let search = Entry::new("ytsearch10:news live 24/7 livestream");
        let ytdlp::Listing::Many(found) = tool.list(&search).await.unwrap() else {
            panic!("keine Liste");
        };
        for entry in found {
            let Ok(ytdlp::Listing::Single { live: true, .. }) = tool.list(&entry).await else {
                continue;
            };
            let live = Audio::Live(Box::new(tool.clone().live(entry.link)));
            let input = live.prepare(&Arc::default()).await.unwrap().input;
            let ready = input.make_playable_async(
                songbird::input::codecs::get_codec_registry(),
                songbird::input::codecs::get_probe(),
            );
            let input = tokio::time::timeout(Duration::from_secs(40), ready).await;
            assert!(input.unwrap().unwrap().is_playable());
            return;
        }
        panic!("kein laufender Livestream gefunden");
    }

    #[tokio::test]
    #[ignore = "braucht Internet, yt-dlp, ffmpeg und einen leeren DISCORD_BMI_MUSIC_DIR"]
    async fn playlist_plays_first_title_and_keeps_the_rest() {
        assert!(std::env::var_os("DISCORD_BMI_MUSIC_DIR").is_some());
        let client = super::super::client().unwrap();
        let link = "https://www.youtube.com/@BlenderOfficial/shorts";
        let mut pending = VecDeque::from([Entry::new(link)]);
        let first = next(&client, Owner::default(), &mut pending).await.unwrap();
        assert!(pending.len() > 5, "{}", pending.len());
        let second = next(&client, Owner::default(), &mut pending).await.unwrap();
        assert_ne!(first.title, second.title);
        assert_ne!(first.entry.link, second.entry.link);
        assert_eq!(files(&library::root()).await, 2);
    }

    #[tokio::test]
    #[ignore = "braucht Internet und ffmpeg"]
    async fn radio_is_streamed() {
        let client = super::super::client().unwrap();
        let radio = Url::parse("https://ice1.somafm.com/groovesalad-128-mp3").unwrap();
        assert!(streamable(&client, &radio).await);
        let audio = Audio::Http(client, radio);
        let input = audio.prepare(&Arc::default()).await.unwrap().input;
        let ready = input.make_playable_async(
            songbird::input::codecs::get_codec_registry(),
            songbird::input::codecs::get_probe(),
        );
        let input = tokio::time::timeout(Duration::from_secs(20), ready).await;
        assert!(input.unwrap().unwrap().is_playable());
    }

    #[test]
    fn search_prefixes_are_recognised() {
        for good in [
            "ytsearch:lied",
            "ytsearch5:ein lied",
            "scsearch3:x",
            "ytsearchdate:x",
        ] {
            assert!(is_search(good), "{good}");
        }
        for bad in [
            "lied",
            "search:x",
            "ytsearch:",
            ":ythistory",
            "AC/DC search: x",
            "a:b",
        ] {
            assert!(!is_search(bad), "{bad}");
        }
    }

    #[tokio::test]
    #[ignore = "requires ffmpeg in PATH"]
    async fn downloads_converts_and_caches_once() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let requests = Arc::new(AtomicUsize::new(0));
        let counter = requests.clone();
        let app = Router::new()
            .route(
                "/m/alt.wav",
                get(|| async { (StatusCode::FOUND, [(LOCATION, "/m/neu.wav")]) }),
            )
            .route(
                "/m/neu.wav",
                get(move || async move {
                    counter.fetch_add(1, Ordering::SeqCst);
                    wav()
                }),
            )
            .route("/m/text.mp3", get(|| async { "<html>Anmelden</html>" }));
        let base = serve(app).await;
        let root = temp().await;
        let sources = [base.clone()];
        let link = base.join("alt.wav").unwrap();
        let load = || obtain(&root, &sources, &link, Client::builder());
        // Gleichzeitige Anfragen teilen sich einen Download.
        let (a, b) = tokio::join!(load(), load());
        let path = a.unwrap().unwrap();
        assert_eq!(b.unwrap().unwrap(), path);
        assert_eq!(requests.load(Ordering::SeqCst), 1);
        assert_eq!(files(&root).await, 1);
        let path = search::audio(path).await.unwrap();
        let input = Audio::File(path)
            .prepare(&Arc::default())
            .await
            .unwrap()
            .input;
        assert!(input.is_playable());
        drop(input);

        let text = base.join("text.mp3").unwrap();
        let err = obtain(&root, &sources, &text, Client::builder())
            .await
            .unwrap_err();
        assert!(err.contains("FFmpeg"), "{err}");
        assert_eq!(files(&root).await, 1);
        fs::remove_dir_all(root).await.unwrap();
    }
}
