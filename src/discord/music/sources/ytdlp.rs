//! Lädt, listet und streamt beliebige Adressen mit yt-dlp, ohne Grenze für Anbieter,
//! Größe oder Dauer. Eigene Optionen legt der Betreiber in den Musikordner, Cookies
//! hinterlegt er im Dashboard, siehe `cookies`.
//!
//! Der gesamte Verkehr läuft über einen lokalen Proxy, der nur öffentliche Adressen
//! verbindet. Sonst könnten Servermitglieder über Links und Weiterleitungen das
//! Heimnetz und das ungeschützte Dashboard erreichen.
use super::{
    audio::{decode, Pipe},
    search,
};
use crate::{
    discord::{
        music::cookies::{self, Jar, Owner, Why},
        tr,
    },
    journal::{self, Level},
};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    net::{IpAddr, SocketAddr},
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{
    fs,
    io::{copy_bidirectional, AsyncReadExt, AsyncWriteExt},
    net::{lookup_host, TcpListener, TcpStream},
    process::Command,
    task::JoinSet,
};

pub(super) const MISSING: &str = "yt-dlp fehlt beim Bot-Host.";
const FAILED: &str = "yt-dlp konnte diesen Link nicht laden.";
/// Mehr hilft Mitgliedern nicht. Was ein Admin tun kann, ergänzt das Dashboard.
pub(super) const SIGN_IN: &str = "YouTube verlangt gerade eine Anmeldung.";
pub(super) const AGE: &str = "Dieses Video ist nur für angemeldete Erwachsene.";
pub(super) const MEMBERS: &str = "Dieses Video ist nur für zahlende Kanalmitglieder.";
/// Steht im Protokoll, sobald YouTube eine Anmeldung nicht mehr annimmt.
const REJECTED: &str = "YouTube nimmt die hinterlegte Anmeldung nicht mehr an.";
/// Eine Seite, die es nur angemeldet gibt.
const PRIVATE: &str = ":ytsubs";
const PROBE_TIME: Duration = Duration::from_secs(60);
const MEDIA: &str = "media";
/// Optionen des Betreibers im Musikordner, eine je Zeile wie in `yt-dlp.conf`.
const CONFIG: &str = "yt-dlp.conf";

/// Große Kanäle haben Tausende Einträge.
const LIST_TIME: Duration = Duration::from_secs(300);
/// YouTube lehnt einen Teil der Dateiadressen grundlos mit 403 ab. Jeder Versuch
/// fragt den Link neu ab und bekommt eine andere Adresse.
const ATTEMPTS: u32 = 6;
const MAX_HEAD: usize = 64 * 1024;

/// Entscheidet, welche Adressen der Proxy verbinden darf.
pub(super) type Allow = fn(IpAddr) -> bool;

pub(super) fn executable() -> Option<PathBuf> {
    let name = format!("yt-dlp{}", std::env::consts::EXE_SUFFIX);
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(&name)))
        .filter(|p| p.is_file())
        .or_else(|| {
            std::env::split_paths(&std::env::var_os("PATH")?)
                .filter(|d| d.is_absolute())
                .map(|dir| dir.join(&name))
                .find(|p| p.is_file())
        })
}

/// Die Nummer der Fassung, ein Datum. `None`: fehlt oder startet nicht.
pub(super) async fn version() -> Option<String> {
    let mut cmd = Command::new(executable()?);
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    cmd.kill_on_drop(true)
        .args(["--ignore-config", "--version"])
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    let done = tokio::time::timeout(Duration::from_secs(20), cmd.output()).await;
    let done = done.ok()?.ok().filter(|done| done.status.success())?;
    let text = String::from_utf8(done.stdout).ok()?;
    let text = text.trim();
    let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_');
    ((1..=40).contains(&text.len()) && text.bytes().all(plain)).then(|| text.to_owned())
}

async fn connect(host: &str, port: u16, allow: Allow) -> Option<TcpStream> {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    for addr in lookup_host((host, port)).await.ok()? {
        if !allow(addr.ip()) {
            continue;
        }
        let attempt = TcpStream::connect(addr);
        if let Ok(Ok(stream)) = tokio::time::timeout(Duration::from_secs(10), attempt).await {
            return Some(stream);
        }
    }
    None
}

/// Eine Proxy-Verbindung: CONNECT für HTTPS, sonst genau eine HTTP-Anfrage.
async fn relay(mut client: TcpStream, allow: Allow) -> Option<()> {
    let mut buf = Vec::new();
    let end = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
        if buf.len() > MAX_HEAD || client.read_buf(&mut buf).await.ok()? == 0 {
            return None;
        }
    };
    let head = String::from_utf8_lossy(&buf[..end]).into_owned();
    let rest = &buf[end + 4..];
    let mut lines = head.split("\r\n");
    let mut request = lines.next()?.split(' ');
    let (method, target, version) = (request.next()?, request.next()?, request.next()?);

    let tunnel = method == "CONNECT";
    let (host, port, forward) = if tunnel {
        let (host, port) = target.rsplit_once(':')?;
        (host.to_owned(), port.parse().ok()?, String::new())
    } else {
        let url = Url::parse(target).ok().filter(|u| u.scheme() == "http")?;
        let query = url.query().map(|q| format!("?{q}")).unwrap_or_default();
        let mut forward = format!("{method} {}{query} {version}\r\n", url.path());
        for line in lines {
            let name = line.split(':').next()?.to_ascii_lowercase();
            if name != "connection" && !name.starts_with("proxy-") {
                forward.push_str(line);
                forward.push_str("\r\n");
            }
        }
        // Die nächste Anfrage kann einem anderen Host gelten und kommt neu herein.
        forward.push_str("Connection: close\r\n\r\n");
        (
            url.host_str()?.to_owned(),
            url.port_or_known_default()?,
            forward,
        )
    };
    let Some(mut upstream) = connect(&host, port, allow).await else {
        let denied = b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        return client.write_all(denied).await.ok();
    };
    if tunnel {
        let ready = b"HTTP/1.1 200 Connection established\r\n\r\n";
        client.write_all(ready).await.ok()?;
    }
    upstream.write_all(forward.as_bytes()).await.ok()?;
    upstream.write_all(rest).await.ok()?;
    copy_bidirectional(&mut client, &mut upstream)
        .await
        .ok()
        .map(drop)
}

/// Läuft bis zum Abbruch. Danach sind auch alle offenen Verbindungen getrennt.
async fn proxy(listener: TcpListener, allow: Allow) {
    let mut open = JoinSet::new();
    loop {
        tokio::select! {
            Ok((client, _)) = listener.accept() => {
                open.spawn(relay(client, allow));
            }
            Some(_) = open.join_next() => {}
        }
    }
}

/// Fehler beim Laden der Datei selbst, die ein neuer Versuch beheben kann.
fn temporary(error: &str) -> bool {
    ["unable to download video data", "HTTP Error 5", "timed out"]
        .iter()
        .any(|t| error.contains(t))
}

/// Die Originalmeldung kann private URLs und lokale Pfade enthalten.
/// Nur die Einordnung behalten, auch für das Protokoll.
#[derive(Debug, PartialEq)]
pub(super) struct Failure {
    pub shown: String,
    retry: bool,
    pub offline: bool,
}

impl From<&str> for Failure {
    fn from(text: &str) -> Self {
        Self {
            shown: text.into(),
            retry: false,
            offline: false,
        }
    }
}

impl Failure {
    pub fn noted(self) -> String {
        journal::note(Level::Warn, "music", &self.shown);
        self.shown
    }
}

/// So weist YouTube Anfragen ab, die ihm verdächtig vorkommen.
fn wants_sign_in(line: &str) -> bool {
    line.contains("Sign in to confirm") && line.contains("not a bot")
}

/// Was ein Lauf über die benutzte Anmeldung verrät. Mit abgelaufenen Cookies lädt yt-dlp oft
/// einfach ohne Konto weiter und warnt nur, deshalb reicht der Erfolg allein nicht.
fn verdict(done: &std::process::Output) -> Option<Option<Why>> {
    let text = String::from_utf8_lossy(&done.stderr);
    if text.contains("cookies are no longer valid") {
        return Some(Some(Why::Expired));
    }
    if text.lines().any(wants_sign_in) {
        return Some(Some(Why::Refused));
    }
    done.status.success().then_some(None)
}

/// Ob ein Link oder eine Suche zu YouTube führt. Nur dann zählt die Anmeldung.
fn asks_youtube(link: &str) -> bool {
    link.starts_with("ytsearch")
        || link == PRIVATE
        || super::parse_url(link).is_some_and(|url| super::library::is_youtube(&url))
}

/// Was die Prüfung einer Anmeldung ergab.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Probe {
    Good,
    Expired,
    Refused,
    /// In der Datei steckt keine Anmeldung bei YouTube, oder es gibt keine Datei.
    Missing,
    /// yt-dlp fehlt beim Bot-Host.
    Tool,
    /// YouTube war nicht erreichbar oder antwortete unerwartet.
    Unknown,
}

pub(super) async fn probe(root: &Path, home: &Path, allow: Allow) -> Probe {
    match Jar::open(home) {
        Some(jar) if jar.youtube => {}
        _ => return Probe::Missing,
    }
    let absolute = |path: &Path| std::path::absolute(path).ok();
    let (Some(exe), Some(root), Some(home)) = (executable(), absolute(root), absolute(home)) else {
        return Probe::Tool;
    };
    let tool = Tool {
        exe,
        root,
        home,
        owner: Owner::default(),
        allow,
    };
    let run = tool.run(PRIVATE, |cmd| {
        cmd.args(["--flat-playlist", "--dump-single-json"]);
        cmd.args(["--playlist-items", "1", "--extractor-retries", "1"]);
    });
    let done = match tokio::time::timeout(PROBE_TIME, run).await {
        Ok(Ok(done)) => done,
        _ => return Probe::Unknown,
    };
    match verdict(&done) {
        Some(None) => Probe::Good,
        Some(Some(Why::Expired)) => Probe::Expired,
        Some(Some(Why::Refused)) => Probe::Refused,
        None => Probe::Unknown,
    }
}

/// Häufige Gründe in einfachen Worten.
fn plainly(line: &str) -> Option<&'static str> {
    let any = |all: &[&str]| all.iter().any(|part| line.contains(part));
    // Genaue Gründe zuerst: Vor vielen steht zusätzlich „Video unavailable“.
    Some(match line {
        _ if wants_sign_in(line) => tr(SIGN_IN),
        _ if any(&["confirm your age", "age-restricted", "inappropriate for some users"]) => {
            tr(AGE)
        }
        _ if any(&["Music Premium", "YouTube Premium"]) => {
            tr("Dieses Video gibt es nur mit YouTube Premium.")
        }
        _ if any(&["members-only", "available to this channel's members", "Join this channel"]) => {
            tr(MEMBERS)
        }
        _ if any(&["requires payment"]) => tr("Dieses Video muss man kaufen oder leihen."),
        _ if any(&["Private video", "This video is private"]) => tr("Dieses Video ist privat."),
        _ if any(&[
            "in your country",
            "from your location",
            "geo restriction",
            "geo-restricted",
        ]) =>
        {
            tr("Dieser Titel ist im Land des Servers gesperrt.")
        }
        _ if any(&["copyright"]) => tr("Dieser Titel ist wegen des Urheberrechts gesperrt."),
        _ if any(&["DRM"]) => tr("Dieser Titel ist kopiergeschützt und lässt sich nicht abspielen."),
        _ if any(&["Premieres in", "Premiere will begin", "event will begin"]) => {
            tr("Das Video oder der Livestream hat noch nicht begonnen.")
        }
        _ if any(&["HTTP Error 429", "Too Many Requests", "rate-limited"]) => {
            tr("Die Seite bremst gerade, weil zu viele Anfragen kamen. Versuch es in ein paar Minuten noch einmal.")
        }
        _ if any(&["Video unavailable", "video is unavailable", "has been removed", "no longer available", "has been terminated"]) => {
            tr("Dieses Video gibt es nicht mehr.")
        }
        _ if any(&["Unsupported URL"]) => tr("Von dieser Seite kann ich nichts abspielen."),
        _ if any(&["Requested format is not available", "Failed to extract any player response", "nsig extraction failed"]) => {
            tr("Die Seite hat sich geändert, und yt-dlp kommt damit nicht zurecht. Meist hilft ein Update von yt-dlp.")
        }
        _ if any(&["HTTP Error 403"]) => {
            tr("Die Seite hat den Download abgelehnt. Versuch es später noch einmal.")
        }
        _ if any(&["HTTP Error 404", "HTTP Error 410"]) => tr(super::NOTHING),
        _ if any(&["timed out", "HTTP Error 5", "Connection refused", "Connection reset", "name resolution", "getaddrinfo failed"]) => {
            tr("Die Seite antwortet gerade nicht. Versuch es später noch einmal.")
        }
        _ => return None,
    })
}

/// Nur die letzte Fehlerzeile von yt-dlp auswerten.
fn reason(stderr: &str) -> Failure {
    let Some(line) = stderr
        .lines()
        .rev()
        .find_map(|l| l.trim().strip_prefix("ERROR: "))
    else {
        return tr(FAILED).into();
    };
    Failure {
        shown: plainly(line).unwrap_or_else(|| tr(FAILED)).into(),
        retry: temporary(line),
        offline: line.contains("not currently live"),
    }
}

/// Programmordner von FFmpeg, falls es neben dem Programm liegt. Sonst gilt der PATH.
fn ffmpeg_dir() -> Option<PathBuf> {
    let exe = search::ffmpeg();
    exe.is_file().then(|| exe.parent().map(Path::to_owned))?
}

/// Ein Eintrag aus einer Playlist, einem Kanal oder einer Suche.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(in crate::discord::music) struct Entry {
    pub link: String,
    pub title: String,
    /// Position auf der Seite `link`, wenn der Eintrag keine eigene Adresse hat.
    pub item: Option<usize>,
    /// Verschachtelung, begrenzt Playlists, die aufeinander verweisen.
    pub depth: u8,
}

impl Entry {
    pub fn new(link: impl Into<String>) -> Self {
        Self {
            link: link.into(),
            title: String::new(),
            item: None,
            depth: 0,
        }
    }
}

#[derive(Debug, PartialEq)]
pub(super) enum Listing {
    Single { title: String, live: bool },
    Many(Vec<Entry>),
}

fn text(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or_default().trim().to_owned()
}

fn listing(info: &Value, from: &Entry) -> Listing {
    if info["_type"] != "playlist" {
        return Listing::Single {
            title: text(info, "title"),
            live: info["is_live"] == true,
        };
    }
    let mut found = vec![];
    collect(info, from, &mut found);
    Listing::Many(found)
}

fn collect(info: &Value, from: &Entry, found: &mut Vec<Entry>) {
    let entries = info["entries"].as_array().map(Vec::as_slice);
    for (i, entry) in entries.unwrap_or_default().iter().enumerate() {
        if entry.is_null() {
            continue;
        }
        let kind = text(entry, "_type");
        // Kanäle enthalten ihre Reiter als fertige Listen.
        if kind == "playlist" {
            collect(entry, from, found);
            continue;
        }
        let own = text(
            entry,
            if kind.starts_with("url") {
                "url"
            } else {
                "webpage_url"
            },
        );
        let own = Some(own).filter(|l| *l != from.link && super::parse_url(l).is_some());
        found.push(Entry {
            title: text(entry, "title"),
            // Mehrere Medien auf einer Seite haben nur eine Position.
            item: own.is_none().then_some(i + 1),
            link: own.unwrap_or_else(|| from.link.clone()),
            depth: from.depth + 1,
        });
    }
}

/// Geladene Datei samt Titel.
pub(super) struct Media {
    pub path: PathBuf,
    pub title: String,
    /// Der Ton ist schon Opus und braucht keine neue Kodierung.
    pub opus: bool,
}

#[derive(Clone, Debug)]
pub(super) struct Tool {
    exe: PathBuf,
    /// Musikordner mit den Einstellungen des Betreibers.
    root: PathBuf,
    owner: Owner,
    /// Ablage der Cookies, die beim Anlegen galt. Was damit geladen wird, gehört auch dorthin.
    pub(super) home: PathBuf,
    allow: Allow,
}

impl Tool {
    pub fn find(root: &Path, owner: Owner, allow: Allow) -> Option<Self> {
        let root = std::path::absolute(root).ok()?;
        Some(Self {
            exe: executable()?,
            home: owner.home(&root),
            root,
            owner,
            allow,
        })
    }

    fn command(&self, proxy: SocketAddr, jar: Option<&Jar>) -> Command {
        let mut cmd = Command::new(&self.exe);
        #[cfg(windows)]
        cmd.creation_flags(0x08000000);
        cmd.kill_on_drop(true)
            .stdin(Stdio::null())
            // FFmpeg würde für diese Hosts den Proxy umgehen.
            .env_remove("NO_PROXY")
            .env_remove("no_proxy")
            .arg("--ignore-config");
        // Nur der Betreiber setzt Optionen. Die folgenden Argumente haben Vorrang.
        let config = self.root.join(CONFIG);
        if config.is_file() {
            cmd.arg("--config-locations").arg(config);
        }
        if let Some(cache) = cookies::tool_cache(&self.home) {
            cmd.arg("--cache-dir").arg(cache);
            // Auch die Datei des Betreibers darf hier kein anderes Konto einmischen.
            cmd.args(["--no-cookies-from-browser", "--no-cookies"]);
        }
        if let Some(jar) = jar {
            cmd.arg("--cookies").arg(&jar.path);
        }
        if let Some(dir) = ffmpeg_dir() {
            cmd.arg("--ffmpeg-location").arg(dir);
        }
        cmd.args([
            "--no-update",
            "--color",
            "never",
            "--encoding",
            "utf-8",
            "--no-playlist",
            "--socket-timeout",
            "30",
            "--retries",
            "3",
            "--fixup",
            "never",
            "--format",
            "bestaudio/best",
            "--proxy",
            &format!("http://{proxy}"),
        ]);
        cmd
    }

    /// Haengt den Link an. Nach `--` gilt nichts mehr als Option, auch kein Link, der mit
    /// `-` beginnt.
    fn aim(cmd: &mut Command, link: &str) {
        cmd.arg("--").arg(link);
    }

    /// Ein Lauf für `link`. Die Optionen dafür setzt `build`.
    async fn run(
        &self,
        link: &str,
        build: impl FnOnce(&mut Command),
    ) -> Result<std::process::Output, Failure> {
        let (listener, addr) = listen().await.map_err(|_| tr(FAILED))?;
        let jar = Jar::open(&self.home);
        let mut cmd = self.command(addr, jar.as_ref());
        build(&mut cmd);
        Self::aim(&mut cmd, link);
        let done = tokio::select! {
            _ = proxy(listener, self.allow) => return Err(tr(FAILED).into()),
            output = cmd.output() => output.map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => tr(MISSING),
                _ => tr(FAILED),
            })?,
        };
        if let (Some(jar), true) = (&jar, asks_youtube(link)) {
            if verdict(&done).is_some_and(|bad| jar.judge(bad)) {
                journal::note(Level::Warn, "music", REJECTED);
            }
        }
        Ok(done)
    }

    /// Was sich hinter dem Link verbirgt, ohne etwas herunterzuladen.
    pub async fn list(&self, entry: &Entry) -> Result<Listing, Failure> {
        let run = self.run(&entry.link, |cmd| {
            cmd.args(["--flat-playlist", "--dump-single-json"]);
        });
        let output = tokio::time::timeout(LIST_TIME, run)
            .await
            .map_err(|_| tr("yt-dlp braucht zu lange, um diesen Link zu lesen."))??;
        // Fehlt nur ein Teil der Einträge, meldet yt-dlp einen Fehler und liefert den Rest.
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter(|l| l.starts_with('{'))
            .find_map(|l| serde_json::from_str::<Value>(l).ok())
            .map(|info| listing(&info, entry))
            .ok_or_else(|| reason(&String::from_utf8_lossy(&output.stderr)))
    }

    /// Lädt nach `dir` und liefert Datei und Titel. `None`: nichts Ladbares, z. B. ein Livestream.
    pub async fn fetch(&self, entry: &Entry, dir: &Path) -> Result<Option<Media>, Failure> {
        let mut attempt = 1;
        loop {
            // Eigener Ordner je Versuch, damit keine Reste weiterverwendet werden.
            let dir = dir.join(attempt.to_string());
            fs::create_dir(&dir).await.map_err(|_| tr(FAILED))?;
            match self.fetch_once(entry, &dir).await {
                Err(e) if attempt < ATTEMPTS && e.retry => {
                    tracing::info!("yt-dlp: Versuch {attempt} abgelehnt, neuer Versuch");
                    tokio::time::sleep(Duration::from_millis(500) * attempt).await;
                    attempt += 1;
                }
                result => return result,
            }
        }
    }

    async fn fetch_once(&self, entry: &Entry, dir: &Path) -> Result<Option<Media>, Failure> {
        let output = self
            .run(&entry.link, |cmd| {
                cmd.current_dir(dir).args([
                    "--playlist-items",
                    &entry.item.unwrap_or(1).to_string(),
                    "--match-filters",
                    "!is_live",
                    "--no-part",
                    "--no-mtime",
                    "--downloader",
                    "native",
                    "--no-simulate",
                    "--print",
                    "%(acodec)s %(title)s",
                    "--output",
                    MEDIA,
                ]);
            })
            .await?;
        if !output.status.success() {
            return Err(reason(&String::from_utf8_lossy(&output.stderr)));
        }
        let info = String::from_utf8_lossy(&output.stdout);
        let info = info.lines().next().unwrap_or_default();
        let (codec, title) = info.split_once(' ').unwrap_or_default();
        Ok(largest(dir).await.map(|path| Media {
            path,
            title: title.trim().to_owned(),
            opus: codec == "opus",
        }))
    }

    pub fn live(self, link: String) -> Live {
        Live { tool: self, link }
    }
}

/// Eigene Optionen können die Endung ändern oder Nebendateien anlegen.
async fn largest(dir: &Path) -> Option<PathBuf> {
    let mut entries = fs::read_dir(dir).await.ok()?;
    let mut best = None;
    while let Some(entry) = entries.next_entry().await.ok()? {
        let meta = entry.metadata().await.ok().filter(|m| m.is_file());
        let size = meta.map_or(0, |m| m.len());
        if size > best.as_ref().map_or(0, |(n, _)| *n) {
            best = Some((size, entry.path()));
        }
    }
    best.map(|(_, path)| path)
}

async fn listen() -> std::io::Result<(TcpListener, SocketAddr)> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    Ok((listener, addr))
}

/// Livestream. yt-dlp startet erst, wenn der Titel an der Reihe ist.
#[derive(Clone)]
pub(in crate::discord::music) struct Live {
    tool: Tool,
    link: String,
}

impl Live {
    pub async fn start(&self) -> std::io::Result<Pipe> {
        let missing = || std::io::Error::other("kein Datenstrom");
        let (listener, addr) = listen().await?;
        // Seit dem Einreihen können andere Cookies gelten.
        let tool = Tool {
            home: self.tool.owner.home(&self.tool.root),
            ..self.tool.clone()
        };
        let jar = Jar::open(&tool.home);
        let mut cmd = tool.command(addr, jar.as_ref());
        cmd.args(["--quiet", "--playlist-items", "1", "--output", "-"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        Tool::aim(&mut cmd, &self.link);
        let mut source = cmd.spawn()?;
        let media: Stdio = source.stdout.take().ok_or_else(missing)?.try_into()?;
        let (ffmpeg, out) = decode(media)?;
        Ok(Pipe {
            out,
            processes: vec![source, ffmpeg],
            task: tokio::spawn(proxy(listener, tool.allow)).abort_handle(),
            _jar: jar,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Was jemand in Discord eintippt, landet immer hinter `--` und in einem Stück.
    #[test]
    fn no_link_or_search_becomes_an_option() {
        let tool = Tool {
            exe: "yt-dlp".into(),
            root: "gibt-es-nicht".into(),
            owner: Owner::default(),
            home: "gibt-es-nicht".into(),
            allow: |_| false,
        };
        for evil in [
            "--exec=calc",
            "--exec calc",
            "-o/etc/passwd",
            "--config-locations=/tmp/x",
            "--cookies-from-browser=firefox",
            "--",
            "https://a.example/x\" --exec \"calc",
            "ytsearch1:x; rm -rf / && $(calc) `calc` | calc",
            "ytsearch1:--exec calc\n--exec calc",
        ] {
            let mut cmd = tool.command(([127, 0, 0, 1], 1).into(), None);
            Tool::aim(&mut cmd, evil);
            let args: Vec<_> = cmd.as_std().get_args().collect();
            let end = args.iter().position(|arg| *arg == "--").unwrap();
            assert_eq!(args[end + 1..], [evil]);
            assert_eq!(args[0], "--ignore-config");
        }
        // Als Link kommt so etwas gar nicht erst durch.
        for evil in [
            "--exec=calc",
            "-x",
            "file:///etc/passwd",
            "concat:/etc/passwd",
        ] {
            assert!(super::super::parse_url(evil).is_none(), "{evil}");
        }
    }

    #[test]
    fn every_scope_runs_with_its_own_cookies_and_cache() {
        use serenity::all::GuildId;
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let bot = uuid::Uuid::from_u128(1);
        let line = ".example.org\tTRUE\t/\tTRUE\t1893456000\tA\tPLATZHALTER";
        let own = cookies::scoped(&root, bot, Some(5));
        cookies::save(&root, line).unwrap();
        cookies::save(&own, line).unwrap();
        let args = |guild| {
            let owner = Owner::new(&bot.to_string(), GuildId::new(guild));
            let tool = Tool {
                exe: "yt-dlp".into(),
                root: root.clone(),
                owner,
                home: owner.home(&root),
                allow: |_| false,
            };
            let jar = Jar::open(&tool.home).unwrap();
            let cmd = tool.command(([127, 0, 0, 1], 1).into(), Some(&jar));
            let args = cmd.as_std().get_args();
            let args: Vec<_> = args.map(PathBuf::from).collect();
            let after = |name: &str| {
                let at = args.iter().rposition(|arg| arg == Path::new(name))?;
                args.get(at + 1).cloned()
            };
            assert_eq!(after("--cookies"), Some(jar.path.clone()));
            (jar.path.parent().unwrap().to_owned(), after("--cache-dir"))
        };
        assert_eq!(args(5), (own.clone(), Some(own.join(".yt-dlp"))));
        // Mit den Cookies für alle bleibt der Aufruf, wie er war.
        assert_eq!(args(6), (root.clone(), None));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_rejected_login_shows_even_when_the_song_loads() {
        #[cfg(unix)]
        use std::os::unix::process::ExitStatusExt;
        #[cfg(windows)]
        use std::os::windows::process::ExitStatusExt;
        let done = |code, text: &str| std::process::Output {
            status: std::process::ExitStatus::from_raw(code),
            stdout: vec![],
            stderr: text.into(),
        };
        let old = "WARNING: [youtube] The provided YouTube account cookies are no longer valid. They have likely been rotated in the browser as a security measure.";
        let ask = "ERROR: [youtube] x: Sign in to confirm you’re not a bot.";
        for (code, text, wanted) in [
            (0, "", Some(None)),
            (0, "WARNING: [youtube] etwas anderes", Some(None)),
            (0, old, Some(Some(Why::Expired))),
            (256, old, Some(Some(Why::Expired))),
            (256, ask, Some(Some(Why::Refused))),
            // Daran ist nicht die Anmeldung schuld.
            (256, "ERROR: [youtube] x: Private video", None),
            (256, "ERROR: The read operation timed out", None),
        ] {
            assert_eq!(verdict(&done(code, text)), wanted, "{text}");
        }
        for link in [
            "ytsearch5:lied",
            PRIVATE,
            "https://youtu.be/aqz-KE-bpKQ",
            "https://music.youtube.com/x",
        ] {
            assert!(asks_youtube(link), "{link}");
        }
        for link in [
            "https://soundcloud.com/x",
            "https://youtube.com.example.org/",
            "lied",
        ] {
            assert!(!asks_youtube(link), "{link}");
        }
    }

    #[tokio::test]
    async fn without_a_youtube_login_nothing_is_asked() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        assert_eq!(probe(&root, &root, |_| false).await, Probe::Missing);
        let line = ".example.org\tTRUE\t/\tTRUE\t1893456000\tA\tB";
        cookies::save(&root, line).unwrap();
        assert_eq!(probe(&root, &root, |_| false).await, Probe::Missing);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    #[ignore = "braucht Internet und yt-dlp"]
    async fn youtube_rejects_made_up_cookies() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let line = |name| format!(".youtube.com\tTRUE\t/\tTRUE\t1893456000\t{name}\tfiktiv\n");
        let text = ["LOGIN_INFO", "SAPISID", "SID", "__Secure-3PAPISID"].map(line);
        cookies::save(&root, &text.concat()).unwrap();
        let found = probe(&root, &root, super::super::is_public).await;
        assert_eq!(found, Probe::Expired);
        assert!(cookies::health(&root).bad.is_some());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn errors_are_short_and_plain() {
        let text = "WARNING: x\nERROR: [a] 1: `Weg`; please report this issue on https://x\n";
        assert_eq!(reason(text), FAILED.into());
        assert_eq!(
            reason("ERROR: https://example.org/?token=privat"),
            FAILED.into()
        );
        assert!(reason("ERROR: channel is not currently live").offline);
        assert_eq!(reason("kaputt"), FAILED.into());
    }

    #[test]
    fn a_demanded_sign_in_is_said_plainly() {
        // YouTube schreibt den Apostroph mal gerade, mal gebogen.
        for quote in ["'", "’"] {
            let line = format!("[youtube] 90RLzVUuXe4: Sign in to confirm you{quote}re not a bot. Use --cookies-from-browser or --cookies for the authentication. See https://github.com/yt-dlp/yt-dlp/wiki/FAQ");
            let found = reason(&format!("WARNING: x\nERROR: {line}\n"));
            assert_eq!(found.shown, SIGN_IN);
            assert!(!found.retry);
        }
        // Eine Altersprüfung ist etwas anderes.
        let age = reason("ERROR: [youtube] x: Sign in to confirm your age");
        assert_eq!(age.shown, AGE);
    }

    #[test]
    fn common_errors_are_explained_without_the_original() {
        for (line, wanted) in [
            ("Private video. Sign in if you've been granted access to this video", "privat"),
            ("Video unavailable. This video is private", "privat"),
            ("Video unavailable. The uploader has not made this video available in your country", "Land"),
            ("Video unavailable. This video contains content from X, who has blocked it on copyright grounds", "Urheberrecht"),
            ("Video unavailable", "nicht mehr"),
            ("Video unavailable. This video is no longer available because the YouTube account associated with this video has been terminated.", "nicht mehr"),
            ("Join this channel to get access to members-only content like this video", "Kanalmitglieder"),
            ("The following content is not available on this app: This video is only available to Music Premium members", "Premium"),
            ("Premieres in 3 hours", "noch nicht begonnen"),
            ("This live event will begin in 20 minutes.", "noch nicht begonnen"),
            ("Unable to download webpage: HTTP Error 429: Too Many Requests", "bremst"),
            ("unable to download video data: HTTP Error 403: Forbidden", "abgelehnt"),
            ("[DRM] The requested site is known to use DRM protection.", "kopiergeschützt"),
            ("Requested format is not available. Use --list-formats for a list", "Update"),
            ("Unable to download API page: The read operation timed out", "antwortet gerade nicht"),
        ] {
            let found = reason(&format!("ERROR: [youtube] aqz-KE-bpKQ: {line}\n"));
            assert!(found.shown.contains(wanted), "{line}: {}", found.shown);
            assert!(!found.shown.contains('`') && !found.shown.contains("aqz"), "{line}");
        }
    }

    #[tokio::test]
    #[ignore = "braucht Internet und yt-dlp"]
    async fn ytdlp_reads_the_copy_of_the_cookies() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let line = ".example.org\tTRUE\t/\tTRUE\t1893456000.5\tA\tB";
        crate::discord::music::cookies::save(&root, line).unwrap();
        let tool = Tool::find(&root, Owner::default(), super::super::is_public).unwrap();
        let entry = Entry::new("https://www.youtube.com/watch?v=aqz-KE-bpKQ");
        let found = tool.list(&entry).await.unwrap();
        assert!(matches!(found, Listing::Single { live: false, .. }));
        // Nur die verschlüsselte Fassung bleibt.
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
        // Ein kaputtes Format fiele hier auf, yt-dlp bricht dann ab.
        std::fs::remove_file(root.join("cookies.sealed")).unwrap();
        std::fs::write(root.join("cookies.txt"), "kaputt").unwrap();
        assert!(tool.list(&entry).await.is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn only_download_errors_are_retried() {
        let text = "ERROR: unable to download video data: HTTP Error 403: Forbidden";
        assert!(reason(text).retry);
        assert!(!reason("ERROR: [youtube] x: Private video").retry);
        assert!(!temporary(MISSING));
    }

    #[test]
    fn listings_cover_playlists_channels_and_pages() {
        let from = Entry::new("https://a.example/seite");
        let info = serde_json::json!({"_type": "playlist", "entries": [
            {"_type": "url", "url": "https://a.example/1", "title": "Eins"},
            null,
            {"_type": "playlist", "entries": [{"_type": "url", "url": "https://a.example/2"}]},
            {"_type": "url", "url": "http://127.0.0.1:9090/", "title": "Intern"},
            {"title": "Ohne Adresse", "webpage_url": "https://a.example/seite"},
        ]});
        let Listing::Many(found) = listing(&info, &from) else {
            panic!("keine Liste");
        };
        let found: Vec<_> = found.iter().map(|e| (e.link.as_str(), e.item)).collect();
        assert_eq!(
            found,
            [
                ("https://a.example/1", None),
                ("https://a.example/2", None),
                ("https://a.example/seite", Some(4)),
                ("https://a.example/seite", Some(5)),
            ]
        );
        let info = serde_json::json!({"title": "Radio", "is_live": true});
        let live = Listing::Single {
            title: "Radio".into(),
            live: true,
        };
        assert_eq!(listing(&info, &from), live);
    }

    async fn through_proxy(allow: Allow) -> (reqwest::StatusCode, String) {
        use axum::{http::Uri, routing::get, Router};
        let site = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let target = format!("http://{}/a?b=c", site.local_addr().unwrap());
        let app = Router::new().route("/a", get(|uri: Uri| async move { uri.to_string() }));
        tokio::spawn(async move { axum::serve(site, app).await.unwrap() });
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(proxy(listener, allow));
        let client = reqwest::Client::builder()
            .proxy(reqwest::Proxy::all(format!("http://{addr}")).unwrap())
            .build()
            .unwrap();
        let response = client.get(target).send().await.unwrap();
        (response.status(), response.text().await.unwrap())
    }

    #[tokio::test]
    async fn proxy_forwards_public_and_blocks_internal_addresses() {
        let (status, body) = through_proxy(|_| true).await;
        assert_eq!((status.as_u16(), body.as_str()), (200, "/a?b=c"));
        let (status, _) = through_proxy(super::super::is_public).await;
        assert_eq!(status.as_u16(), 403);
    }
}
