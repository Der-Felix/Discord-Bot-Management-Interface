use super::{audio::Audio, cookies::Owner, library, shorten, sources, Request};
use crate::discord::tr;
use reqwest::Url;
use serenity::all::{Context, CreateActionRow, CreateButton};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{fs, process::Command, sync::Semaphore};

pub(super) fn key(path: &Path) -> String {
    let mut h = DefaultHasher::new();
    path.hash(&mut h);
    format!("{:016x}", h.finish())
}

pub(super) fn label(path: &Path) -> String {
    let value = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .replace(['\n', '\r', '`'], " ");
    if path
        .parent()
        .and_then(|p| p.file_name())
        .is_some_and(|p| p == sources::DIR || p.to_string_lossy().starts_with(".uploads-"))
    {
        if let Some((_, name)) = value.split_once("__") {
            return name.into();
        }
    }
    value
}

/// `home` ist die Ablage, deren geladene Titel der Server sehen darf.
pub(super) async fn scan(
    root: &Path,
    home: &Path,
    query: &str,
    id: Option<&str>,
    scope: &str,
) -> Vec<PathBuf> {
    let (Ok(root), Ok(home)) = (root.canonicalize(), home.canonicalize()) else {
        return vec![];
    };
    let words = query.to_lowercase();
    let mut hits = vec![];
    let allowed = sources::prefixes(&root).await;
    for folder in ["", "youtube", "spotify", sources::DIR, scope] {
        let place = if folder == sources::DIR { &home } else { &root };
        let dir = place.join(folder);
        if dir.is_symlink() {
            continue;
        }
        let Ok(mut entries) = fs::read_dir(dir).await else {
            continue;
        };
        while let Ok(Some(entry)) = entries.next_entry().await {
            let path = entry.path();
            if !path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|ext| library::EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
            {
                continue;
            }
            // Titel aus nicht mehr freigegebenen Quellen bleiben unsichtbar.
            if folder == sources::DIR {
                let file = entry.file_name();
                let file = file.to_string_lossy();
                if !allowed.iter().any(|p| file.starts_with(p.as_str())) {
                    continue;
                }
            }
            if id.is_some_and(|wanted| key(&path) != wanted) {
                continue;
            }
            let name = label(&path).to_lowercase();
            if !words.split_whitespace().all(|w| name.contains(w)) {
                continue;
            }
            if !entry.file_type().await.is_ok_and(|t| t.is_file()) {
                continue;
            }
            hits.push(path);
            if id.is_some() {
                return hits;
            }
        }
    }
    hits.sort_by_key(|p| (label(p).to_lowercase() != words, label(p)));
    hits.truncate(5);
    hits
}

pub(super) async fn resolve(
    owner: Owner,
    id: &str,
    scope: &str,
) -> Result<sources::Titled, String> {
    let root = library::root();
    let path = scan(&root, &owner.home(&root), "", Some(id), scope)
        .await
        .pop()
        .ok_or(tr("Datei nicht mehr vorhanden. Bitte erneut suchen."))?;
    if path.parent().is_some_and(|p| p.ends_with(sources::DIR)) {
        sources::touch(&path);
    }
    let title = format!("`{}`", shorten(&label(&path), 80));
    let entry = sources::Entry::new(format!("local://{id}"));
    let audio = Audio::File(audio(path).await?);
    Ok(sources::Titled::new(audio, title, entry))
}

static CONVERT: Semaphore = Semaphore::const_new(1);
/// Direkt abspielbare Datei, bei anderen Formaten eine umgewandelte Kopie.
pub(super) async fn audio(path: PathBuf) -> Result<PathBuf, String> {
    let ext = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    if matches!(ext.as_str(), "mp3" | "ogg" | "flac" | "wav" | "aac" | "m4a") {
        return Ok(path);
    }
    let _permit = CONVERT
        .try_acquire()
        .map_err(|_| tr("FFmpeg ist beschäftigt. Versuche es gleich noch einmal."))?;
    let error = tr("Die lokale Datei konnte nicht konvertiert werden.");
    let dir = path.parent().ok_or(error)?.join(".converted");
    fs::create_dir_all(&dir).await.map_err(|_| error)?;
    if dir.is_symlink() {
        return Err(error.into());
    }
    let out = dir.join(format!("{}.ogg", key(&path)));
    if let Ok(meta) = fs::symlink_metadata(&out).await {
        if !meta.is_file() {
            return Err(error.into());
        }
        let source = fs::metadata(&path)
            .await
            .and_then(|m| m.modified())
            .map_err(|_| error)?;
        if meta.modified().is_ok_and(|t| t >= source) {
            return Ok(out);
        }
    }
    transcode(&path, &out).await?;
    Ok(out)
}

/// Höchstens zwei Minuten Laufzeit und 256 MiB Ausgabe.
pub(super) async fn transcode(path: &Path, out: &Path) -> Result<(), String> {
    convert(path, out, OPUS, true).await
}

/// Ohne Grenzen, für Downloads mit yt-dlp. Opus wird unverändert übernommen, das
/// erhält die Qualität der Quelle.
pub(super) async fn transcode_all(path: &Path, out: &Path, opus: bool) -> Result<(), String> {
    let copy = &["-map", "0:a:0", "-vn", "-c:a", "copy"];
    if opus && convert(path, out, copy, false).await.is_ok() {
        return Ok(());
    }
    convert(path, out, OPUS, false).await
}

/// Ausschnitt für das Soundboard: Beginn und Länge in Sekunden.
pub(super) async fn clip(
    path: &Path,
    out: &Path,
    (start, length): (u32, u32),
) -> Result<(), String> {
    let (start, length) = (start.to_string(), length.to_string());
    let cut = ["-ss", &start, "-t", &length];
    convert(path, out, &[&cut, OPUS].concat(), true).await
}

pub(in crate::discord) fn ffmpeg() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| {
            p.parent()
                .map(|d| d.join(format!("ffmpeg{}", std::env::consts::EXE_SUFFIX)))
        })
        .filter(|p| p.is_file())
        .or_else(complete)
        .unwrap_or_else(|| "ffmpeg".into())
}

/// Das normale FFmpeg von Homebrew kann keine Schrift zeichnen. Das vollständige legt Homebrew
/// nicht in den PATH.
fn complete() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    for start in ["/opt/homebrew", "/usr/local"] {
        let file = PathBuf::from(start).join("opt/ffmpeg-full/bin/ffmpeg");
        if file.is_file() {
            return Some(file);
        }
    }
    None
}

pub(in crate::discord) async fn has_ffmpeg() -> bool {
    ffmpeg_version().await.is_some()
}

/// `None`: fehlt oder startet nicht. Leer: Es läuft, nennt aber keine lesbare Fassung.
pub(in crate::discord) async fn ffmpeg_version() -> Option<String> {
    let mut cmd = Command::new(ffmpeg());
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    cmd.kill_on_drop(true)
        .arg("-version")
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    let done = tokio::time::timeout(Duration::from_secs(10), cmd.output()).await;
    let done = done.ok()?.ok().filter(|done| done.status.success())?;
    Some(version_in(&String::from_utf8_lossy(&done.stdout)))
}

/// Aus der ersten Zeile, `ffmpeg version 7.1.1-1ubuntu1 Copyright …`.
fn version_in(text: &str) -> String {
    let rest = text.strip_prefix("ffmpeg version ").unwrap_or_default();
    let found = rest.split_whitespace().next().unwrap_or_default();
    let plain = |b: u8| b.is_ascii_alphanumeric() || b".-_+~:".contains(&b);
    match found.len() <= 60 && found.bytes().all(plain) {
        true => found.to_owned(),
        false => String::new(),
    }
}

/// FFmpeg bis einschließlich `-i`. Es folgen Eingabe und Ausgabe.
pub(super) fn ffmpeg_command(protocol: &str) -> Command {
    let mut cmd = Command::new(ffmpeg());
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    cmd.kill_on_drop(true)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .args([
            "-nostdin",
            "-v",
            "error",
            "-n",
            "-protocol_whitelist",
            protocol,
            "-format_whitelist",
            "mov,matroska,webm,asf,ogg,aiff,mp3,flac,wav,aac,mpegts,flv,avi",
            "-i",
        ]);
    cmd
}

/// Hohe Bitrate, damit die zusätzliche Kodierung nicht hörbar ist.
const OPUS: &[&str] = &[
    "-map", "0:a:0", "-vn", "-ac", "2", "-ar", "48000", "-c:a", "libopus", "-b:a", "256k",
];

async fn convert(path: &Path, out: &Path, codec: &[&str], limited: bool) -> Result<(), String> {
    let error = tr("FFmpeg konnte keine abspielbare Tonspur erzeugen.");
    let dir = out.parent().ok_or(error)?;
    let tmp = dir.join(format!("{}.part", uuid::Uuid::new_v4()));
    let mut cmd = ffmpeg_command("file");
    cmd.arg(path)
        .args(codec)
        .args(["-map_metadata", "-1", "-f", "ogg"])
        .args(if limited { &["-fs", "256M"][..] } else { &[] })
        .arg(&tmp);
    let status = if limited {
        tokio::time::timeout(Duration::from_secs(120), cmd.status()).await
    } else {
        Ok(cmd.status().await)
    };
    if matches!(status,Ok(Ok(ref s)) if s.success())
        && fs::metadata(&tmp)
            .await
            .is_ok_and(|m| m.len() > 0 && (!limited || m.len() < 256 * 1024 * 1024))
        && fs::rename(&tmp, out).await.is_ok()
    {
        return Ok(());
    }
    let _ = fs::remove_file(tmp).await;
    Err(match status {
        Ok(Err(_)) => tr("FFmpeg fehlt. Bitte beim Bot-Host installieren."),
        Err(_) => tr("Konvertierung dauerte länger als zwei Minuten."),
        _ => error,
    }
    .into())
}

/// Beginn der Adressen, die eine Schaltfläche abspielen darf.
pub(in crate::discord) const WATCH: &str = "https://www.youtube.com/watch?v=";

fn youtube_url(query: &str) -> Url {
    let mut url = Url::parse("https://www.youtube.com/results").unwrap();
    url.query_pairs_mut().append_pair("search_query", query);
    url
}

async fn videos(query: &str) -> Option<Vec<CreateButton>> {
    let api_key = std::env::var("YOUTUBE_API_KEY").ok()?;
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(5))
        .build()
        .ok()?;
    let mut url = Url::parse("https://www.googleapis.com/youtube/v3/search").ok()?;
    url.query_pairs_mut().extend_pairs([
        ("part", "snippet"),
        ("type", "video"),
        ("maxResults", "3"),
        ("q", query),
        ("fields", "items(id/videoId,snippet/title)"),
    ]);
    let response = client
        .get(url)
        .header("X-Goog-Api-Key", api_key)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    let data: serde_json::Value = serde_json::from_slice(&response.bytes().await.ok()?).ok()?;
    Some(
        data["items"]
            .as_array()?
            .iter()
            .filter_map(|v| {
                let id = v["id"]["videoId"].as_str()?;
                let title = v["snippet"]["title"].as_str()?;
                Some(
                    CreateButton::new_link(format!("https://www.youtube.com/watch?v={id}"))
                        .label(shorten(title, 40)),
                )
            })
            .collect(),
    )
}

pub(super) async fn show(ctx: &Context, req: &Request<'_>, query: &str) -> serenity::Result<()> {
    if query.is_empty() || query.chars().count() > 100 {
        return req
            .say(ctx, tr("Gib einen Suchtext mit 1 bis 100 Zeichen ein."))
            .await;
    }
    let root = library::root();
    let (owner, scope) = (req.owner(), req.scope(ctx));
    let home = owner.home(&root);
    let (hits, online) = tokio::join!(
        scan(&root, &home, query, None, &scope),
        sources::youtube_search(owner, query, 5)
    );
    // Ohne yt-dlp bleiben nur Links, die sich im Browser öffnen.
    let playable = online.is_some();
    let videos = if playable { None } else { videos(query).await };
    let mut rows = vec![];
    let mut text = if hits.is_empty() {
        tr("Keine lokale Datei gefunden.").to_owned()
    } else {
        tr("**Bibliothek** · Zum Abspielen eine Nummer wählen").to_owned()
    };
    let mut buttons = vec![];
    for (i, p) in hits.iter().enumerate() {
        let n = i + 1;
        text.push_str(&format!("\n{n}. `{}`", shorten(&label(p), 75)));
        buttons.push(CreateButton::new(format!("menu:local://{}", key(p))).label(format!("▶ {n}")));
    }
    if !buttons.is_empty() {
        rows.push(CreateActionRow::Buttons(buttons));
    }
    let mut buttons = vec![];
    for entry in online.unwrap_or_default().into_iter().take(5) {
        let id = format!("menu:{}", entry.link);
        if !entry.link.starts_with(WATCH) || id.len() > 100 {
            continue;
        }
        if buttons.is_empty() {
            text.push_str(tr("\n\n**YouTube**"));
        }
        let n = hits.len() + buttons.len() + 1;
        let title = entry.title.replace(['`', '\n', '\r'], " ");
        text.push_str(&format!("\n{n}. `{}`", shorten(&title, 75)));
        buttons.push(CreateButton::new(id).label(format!("▶ {n}")));
    }
    if !buttons.is_empty() {
        rows.push(CreateActionRow::Buttons(buttons));
    }
    if let Some(links) = videos {
        for link in links {
            rows.push(CreateActionRow::Buttons(vec![link]));
        }
    }
    rows.push(CreateActionRow::Buttons(vec![CreateButton::new_link(
        youtube_url(query).to_string(),
    )
    .label(tr("Auf YouTube suchen"))]));
    if !playable {
        text.push_str(tr(
            "\n\nYouTube-Links öffnen sich außerhalb des Sprachkanals.",
        ));
    }
    req.finish(ctx, text, rows).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    #[tokio::test]
    #[ignore = "requires ffmpeg in PATH"]
    async fn upload_convert_search_and_play() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let scope = ".uploads-1-2";
        let dir = root.join(scope);
        fs::create_dir_all(&dir).await.unwrap();
        let source = dir.join("sample.part");
        let out = dir.join("youtube-Abc_123-456__Eigene Aufnahme.ogg");
        assert!(Command::new("ffmpeg")
            .args([
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "anullsrc=r=48000:cl=stereo",
                "-t",
                "0.25",
                "-f",
                "mp3"
            ])
            .arg(&source)
            .status()
            .await
            .unwrap()
            .success());
        transcode(&source, &out).await.unwrap();
        let hits = scan(&root, &root, "aufnahme", None, scope).await;
        assert_eq!(hits.len(), 1);
        assert_eq!(label(&hits[0]), "Eigene Aufnahme");
        assert!(scan(&root, &root, "aufnahme", None, ".uploads-1-3")
            .await
            .is_empty());
        let linked = super::super::upload::linked(&root, scope, "youtube/Abc_123-456")
            .await
            .unwrap();
        let linked = audio(linked).await.unwrap();
        let input = Audio::File(linked)
            .prepare(&Arc::default())
            .await
            .unwrap()
            .input;
        assert!(input.is_playable());
        drop(input);
        fs::remove_dir_all(root).await.unwrap();
    }
    #[test]
    fn ffmpeg_names_its_version() {
        let line = "ffmpeg version 7.1.1-1ubuntu1 Copyright (c) 2000-2025\nbuilt with gcc";
        assert_eq!(version_in(line), "7.1.1-1ubuntu1");
        let long = format!("ffmpeg version {} x", "1".repeat(61));
        for odd in [
            "",
            "ffmpeg",
            "ffmpeg version ",
            "ffmpeg version <b> x",
            &long,
        ] {
            assert_eq!(version_in(odd), "", "{odd}");
        }
    }

    #[test]
    fn search_url_encodes_one_query() {
        let query = "Bär & C# + D";
        let url = youtube_url(query);
        assert_eq!(url.query_pairs().count(), 1);
        assert_eq!(url.query_pairs().next().unwrap().1, query);
    }
    #[tokio::test]
    async fn search_buttons_select_only_library_files() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&root).await.unwrap();
        for f in ["Abend Wind.mp3", "wind.txt", "wind.wav"] {
            fs::write(root.join(f), b"x").await.unwrap();
        }
        let hits = scan(&root, &root, "WIND abend", None, ".uploads-test").await;
        assert_eq!(hits.len(), 1);
        assert_eq!(
            scan(&root, &root, "", Some(&key(&hits[0])), ".uploads-test").await,
            hits
        );
        assert!(scan(&root, &root, "", Some("../wind.txt"), ".uploads-test")
            .await
            .is_empty());
        fs::remove_dir_all(root).await.unwrap();
    }
    #[tokio::test]
    #[ignore = "requires ffmpeg in PATH"]
    async fn converts_local_silent_video_audio() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&root).await.unwrap();
        let file = root.join("Stille mit Leerzeichen.mp4");
        assert!(Command::new("ffmpeg")
            .args([
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "anullsrc=r=48000:cl=stereo",
                "-t",
                "0.25",
                "-c:a",
                "aac"
            ])
            .arg(&file)
            .status()
            .await
            .unwrap()
            .success());
        let file = file.canonicalize().unwrap();
        for _ in 0..2 {
            let ready = audio(file.clone()).await.unwrap();
            let playable = Audio::File(ready)
                .prepare(&Arc::default())
                .await
                .unwrap()
                .input;
            assert!(playable.is_playable());
        }
        fs::remove_dir_all(root).await.unwrap();
    }
}
