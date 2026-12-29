use crate::discord::tr;
use reqwest::{Client, Url};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

pub(super) fn root() -> PathBuf {
    std::env::var_os("DISCORD_BMI_MUSIC_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("music"))
}
pub(super) const EXTENSIONS: &[&str] = &[
    "mp3", "ogg", "flac", "wav", "aac", "m4a", "mp4", "webm", "mkv", "mov", "wma", "opus", "aiff",
];
#[derive(Debug, PartialEq)]
pub(super) enum Item {
    Youtube(String),
    Spotify(String),
}

fn on_domain(url: &Url, base: &str) -> bool {
    let host = url.host_str().unwrap_or_default().trim_end_matches('.');
    host == base || host.strip_suffix(base).is_some_and(|p| p.ends_with('.'))
}

pub(super) fn is_youtube(url: &Url) -> bool {
    ["youtu.be", "youtube.com", "youtube-nocookie.com"]
        .iter()
        .any(|base| on_domain(url, base))
}

pub(super) fn identify(url: &Url) -> Result<Option<Item>, &'static str> {
    let domain = |base: &str| on_domain(url, base);
    let parts: Vec<_> = url.path().trim_matches('/').split('/').collect();
    let valid = |id: &str, len, video| {
        id.len() == len
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || (video && matches!(b, b'_' | b'-')))
    };
    if is_youtube(url) {
        let id = match parts.as_slice() {
            [id] if domain("youtu.be") => Some(id.to_string()),
            ["watch"] => url
                .query_pairs()
                .find(|(k, _)| k == "v")
                .map(|(_, v)| v.into_owned()),
            ["shorts" | "live" | "embed", id] => Some(id.to_string()),
            _ => None,
        };
        return id
            .filter(|s| valid(s, 11, true))
            .map(|s| Some(Item::Youtube(s)))
            .ok_or(tr(
                "Bitte verlinke ein einzelnes YouTube-Video, keine Playlist.",
            ));
    }
    if domain("spotify.com")
        || domain("spotify.link")
        || domain("spotify.app.link")
        || domain("spoti.fi")
    {
        let id = match parts.as_slice() {
            ["track", id] => Some(*id),
            [prefix, "track", id] if prefix.starts_with("intl-") || *prefix == "embed" => Some(*id),
            _ => None,
        };
        return id
            .filter(|s| valid(s, 22, false))
            .map(|s| Some(Item::Spotify(s.to_owned())))
            .ok_or(tr(
                "Bitte nutze einen einzelnen Spotify-Titel als https://open.spotify.com/track/…",
            ));
    }
    Ok(None)
}

impl Item {
    pub(super) fn key(&self) -> String {
        match self {
            Self::Youtube(id) => format!("youtube/{id}"),
            Self::Spotify(id) => format!("spotify/{id}"),
        }
    }

    async fn lookup(&self, root: &Path) -> Option<PathBuf> {
        let root = tokio::fs::canonicalize(root).await.ok()?;
        for ext in EXTENSIONS {
            let path = root.join(self.key()).with_extension(ext);
            if let Ok(file) = tokio::fs::canonicalize(path).await {
                if file.starts_with(&root)
                    && tokio::fs::metadata(&file).await.is_ok_and(|m| m.is_file())
                {
                    return Some(file);
                }
            }
        }
        None
    }

    async fn title(&self, client: &Client) -> Option<String> {
        let (endpoint, link) = match self {
            Self::Youtube(id) => (
                "https://www.youtube.com/oembed",
                format!("https://www.youtube.com/watch?v={id}"),
            ),
            Self::Spotify(id) => (
                "https://open.spotify.com/oembed",
                format!("https://open.spotify.com/track/{id}"),
            ),
        };
        let mut url = Url::parse(endpoint).ok()?;
        url.query_pairs_mut()
            .append_pair("url", &link)
            .append_pair("format", "json");
        let mut response = client
            .get(url)
            .timeout(Duration::from_secs(3))
            .send()
            .await
            .ok()?;
        if !response.status().is_success() {
            return None;
        }
        let mut data = Vec::new();
        while let Some(bytes) = response.chunk().await.ok()? {
            if data.len() + bytes.len() > 65536 {
                return None;
            }
            data.extend_from_slice(&bytes);
        }
        let json: serde_json::Value = serde_json::from_slice(&data).ok()?;
        let name = json.get("title")?.as_str()?.replace(['`', '\n', '\r'], " ");
        (!name.trim().is_empty()).then(|| super::shorten(name.trim(), 90))
    }

    pub(super) async fn resolve(
        &self,
        client: &Client,
        owner: super::cookies::Owner,
        scope: &str,
    ) -> Result<super::sources::Titled, String> {
        let root = root();
        let (file, name) = tokio::join!(
            async {
                if let Some(path) = self.lookup(&root).await {
                    return Some(path);
                }
                super::upload::linked(&root, scope, &self.key()).await
            },
            self.title(client)
        );
        let label = format!("`{}`", name.unwrap_or_else(|| self.key()));
        let Some(file) = file else {
            if let Self::Youtube(id) = self {
                let link = format!("{}{id}", super::search::WATCH);
                let mut link = [super::sources::Entry::new(link)].into();
                return super::sources::next(client, owner, &mut link)
                    .await
                    .map_err(|e| format!("{label}: {e}"));
            }
            return Err(say!("{label} fehlt auf diesem Server. Wähle „Datei zuordnen“ und sende deine eigene Datei mit `/upload`. Danach funktioniert dieser Link für alle auf dem Server." | "{label} is missing on this server. Choose \"Assign file\" and send your own file with `/upload`. After that this link works for everyone on the server."));
        };
        let file = super::search::audio(file).await?;
        let link = self.link();
        let audio = super::audio::Audio::File(file);
        let entry = super::sources::Entry::new(link);
        Ok(super::sources::Titled::new(audio, label, entry))
    }

    /// Die Adresse ohne alles, was jemand angehaengt hat.
    pub(super) fn link(&self) -> String {
        match self {
            Self::Youtube(id) => format!("{}{id}", super::search::WATCH),
            Self::Spotify(id) => format!("https://open.spotify.com/track/{id}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn parse(s: &str) -> Result<Option<Item>, &'static str> {
        identify(&Url::parse(s).unwrap())
    }
    #[test]
    fn video_variants() {
        for link in [
            "https://youtu.be/abcd_EFG-12?t=10",
            "https://music.youtube.com/watch?list=z&v=abcd_EFG-12",
            "https://www.youtube.com/shorts/abcd_EFG-12",
        ] {
            assert_eq!(parse(link).unwrap().unwrap().key(), "youtube/abcd_EFG-12");
        }
    }
    #[test]
    fn spotify_variants() {
        for prefix in ["", "intl-de/", "embed/"] {
            let link =
                format!("https://open.spotify.com/{prefix}track/0123456789abcdefghijkl?si=ignored");
            assert_eq!(
                parse(&link).unwrap().unwrap().key(),
                "spotify/0123456789abcdefghijkl"
            );
        }
    }
    #[test]
    fn rejects_invalid_ids_and_collections() {
        for link in [
            "https://youtube.com/watch?v=..%2Fsecret12",
            "https://youtu.be/abc",
            "https://youtube.com/playlist?list=x",
            "https://open.spotify.com/album/0123456789abcdefghijkl",
            "https://open.spotify.com/track/invalid",
        ] {
            assert!(parse(link).is_err());
        }
        assert_eq!(parse("https://notyoutube.com/a.mp3"), Ok(None));
    }
    #[tokio::test]
    async fn local_audio_only() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        tokio::fs::create_dir_all(root.join("youtube"))
            .await
            .unwrap();
        let item = parse("https://youtu.be/abcd_EFG-12").unwrap().unwrap();
        let file = root.join("youtube/abcd_EFG-12.flac");
        assert!(item.lookup(&root).await.is_none());
        tokio::fs::write(&file, b"test").await.unwrap();
        assert_eq!(
            item.lookup(&root).await.unwrap(),
            file.canonicalize().unwrap()
        );
        tokio::fs::remove_dir_all(root).await.unwrap();
    }
}
