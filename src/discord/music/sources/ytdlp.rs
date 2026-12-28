//! Lädt, listet und streamt beliebige Adressen mit yt-dlp, ohne Grenze für Anbieter,
//! Größe oder Dauer. Eigene Optionen und Cookies legt der Betreiber in den Musikordner.
//!
//! Der gesamte Verkehr läuft über einen lokalen Proxy, der nur öffentliche Adressen
//! verbindet. Sonst könnten Servermitglieder über Links und Weiterleitungen das
//! Heimnetz und das ungeschützte Dashboard erreichen.
use super::{
    audio::{decode, Pipe},
    search, shorten,
};
use crate::discord::tr;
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
const MEDIA: &str = "media";
/// Optionen des Betreibers im Musikordner, eine je Zeile wie in `yt-dlp.conf`.
const CONFIG: &str = "yt-dlp.conf";
const COOKIES: &str = "cookies.txt";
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

/// Letzte Fehlerzeile von yt-dlp, gekürzt und ohne Markdown.
fn reason(stderr: &str) -> String {
    let Some(line) = stderr
        .lines()
        .rev()
        .find_map(|l| l.trim().strip_prefix("ERROR: "))
    else {
        return tr(FAILED).into();
    };
    let line = line.split("; please report").next().unwrap_or(line);
    format!("{} `{}`", tr(FAILED), shorten(&line.replace('`', "'"), 300))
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
    allow: Allow,
}

impl Tool {
    pub fn find(root: &Path, allow: Allow) -> Option<Self> {
        Some(Self {
            exe: executable()?,
            root: std::path::absolute(root).ok()?,
            allow,
        })
    }

    fn command(&self, proxy: SocketAddr) -> Command {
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
        let cookies = self.root.join(COOKIES);
        if cookies.is_file() {
            cmd.arg("--cookies").arg(cookies);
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

    async fn run(&self, build: impl FnOnce(&mut Command)) -> Result<std::process::Output, String> {
        let (listener, addr) = listen().await.map_err(|_| tr(FAILED))?;
        let mut cmd = self.command(addr);
        build(&mut cmd);
        tokio::select! {
            _ = proxy(listener, self.allow) => Err(tr(FAILED).into()),
            output = cmd.output() => output.map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => tr(MISSING).into(),
                _ => tr(FAILED).into(),
            }),
        }
    }

    /// Was sich hinter dem Link verbirgt, ohne etwas herunterzuladen.
    pub async fn list(&self, entry: &Entry) -> Result<Listing, String> {
        let run = self.run(|cmd| {
            Self::aim(
                cmd.args(["--flat-playlist", "--dump-single-json"]),
                &entry.link,
            );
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
    pub async fn fetch(&self, entry: &Entry, dir: &Path) -> Result<Option<Media>, String> {
        let mut attempt = 1;
        loop {
            // Eigener Ordner je Versuch, damit keine Reste weiterverwendet werden.
            let dir = dir.join(attempt.to_string());
            fs::create_dir(&dir).await.map_err(|_| tr(FAILED))?;
            match self.fetch_once(entry, &dir).await {
                Err(e) if attempt < ATTEMPTS && temporary(&e) => {
                    tracing::info!("yt-dlp: Versuch {attempt} abgelehnt, neuer Versuch");
                    tokio::time::sleep(Duration::from_millis(500) * attempt).await;
                    attempt += 1;
                }
                result => return result,
            }
        }
    }

    async fn fetch_once(&self, entry: &Entry, dir: &Path) -> Result<Option<Media>, String> {
        let output = self
            .run(|cmd| {
                let cmd = cmd.current_dir(dir).args([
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
                Self::aim(cmd, &entry.link);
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
        let mut cmd = self.tool.command(addr);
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
            task: tokio::spawn(proxy(listener, self.tool.allow)).abort_handle(),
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
            let mut cmd = tool.command(([127, 0, 0, 1], 1).into());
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
    fn errors_are_short_and_plain() {
        let text = "WARNING: x\nERROR: [a] 1: `Weg`; please report this issue on https://x\n";
        assert_eq!(reason(text), format!("{FAILED} `[a] 1: 'Weg'`"));
        assert_eq!(reason("kaputt"), FAILED);
    }

    #[test]
    fn only_download_errors_are_retried() {
        let text = "ERROR: unable to download video data: HTTP Error 403: Forbidden";
        assert!(temporary(&reason(text)));
        assert!(!temporary(&reason("ERROR: [youtube] x: Private video")));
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
