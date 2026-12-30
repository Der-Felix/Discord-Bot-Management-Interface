use super::{audio::Audio, library, search, shorten, Request};
use crate::discord::tr;
use serenity::all::*;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};
use tokio::{fs, sync::Semaphore};

const MAX: u64 = 25 * 1024 * 1024;
const TTL: Duration = Duration::from_secs(300);
static UPLOAD: Semaphore = Semaphore::const_new(1);
type Owner = (UserId, GuildId, ChannelId, UserId);
type Pending = HashMap<Owner, (Instant, String)>;
static PENDING: LazyLock<Mutex<Pending>> = LazyLock::new(Default::default);

pub(super) fn scope(bot: UserId, guild: GuildId) -> String {
    format!(".uploads-{bot}-{guild}")
}

/// Löscht alle eigenen Dateien eines Servers.
pub(super) async fn forget_files(bot: UserId, guild: GuildId) {
    let _ = fs::remove_dir_all(library::root().join(scope(bot, guild))).await;
}

pub(super) fn buttons(item: &library::Item) -> Vec<CreateActionRow> {
    vec![CreateActionRow::Buttons(vec![CreateButton::new(format!(
        "menu:bind:{}",
        item.key()
    ))
    .style(ButtonStyle::Primary)
    .label(tr("Datei zuordnen"))])]
}

fn valid_key(key: &str) -> bool {
    let Some((kind, id)) = key.split_once('/') else {
        return false;
    };
    match kind {
        "youtube" => {
            id.len() == 11
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        }
        "spotify" => id.len() == 22 && id.bytes().all(|b| b.is_ascii_alphanumeric()),
        _ => false,
    }
}

pub(in crate::discord) async fn prompt(
    ctx: &Context,
    c: &ComponentInteraction,
    guild: GuildId,
    key: &str,
) -> serenity::Result<()> {
    let owner = (ctx.cache.current_user().id, guild, c.channel_id, c.user.id);
    let binding = key.strip_prefix("bind:").filter(|k| valid_key(k));
    {
        let mut pending = PENDING.lock().unwrap();
        pending.retain(|_, (start, _)| start.elapsed() < TTL);
        pending.remove(&owner);
        if let Some(id) = binding {
            pending.insert(owner, (Instant::now(), id.into()));
        }
    }
    c.create_response(
        ctx,
        CreateInteractionResponse::Defer(CreateInteractionResponseMessage::new().ephemeral(true)),
    )
    .await?;
    let cmd = tokio::time::timeout(Duration::from_secs(3), Command::get_global_commands(ctx))
        .await
        .ok()
        .and_then(Result::ok)
        .and_then(|list| list.into_iter().find(|c| c.name == "upload"))
        .map(|c| format!("</upload:{}>", c.id))
        .unwrap_or_else(|| "`/upload`".into());
    let action=match binding{
        Some(id)=>say!("Für fünf Minuten vorgemerkt · `{id}`\nNutze hier {cmd} und wähle nur **datei**. Ich ordne deinen Upload diesem Link zu." | "Reserved for five minutes · `{id}`\nUse {cmd} here and choose only **file**. I'll assign your upload to this link."),
        None=>say!("Nutze {cmd} und wähle unter **datei** deine eigene Audio- oder Videodatei. Optional kannst du bei **link** einen YouTube- oder Spotify-Link zuordnen." | "Use {cmd} and choose your own audio or video file under **file**. You can also assign a YouTube or Spotify link with **link**."),
    };
    c.edit_response(ctx,EditInteractionResponse::new().content(say!("{action}\nBis 25 MiB. Die Datei bleibt für diesen Server verfügbar. Tritt vorher einem Sprachkanal bei, damit ich sie direkt abspiele." | "{action}\nUp to 25 MiB. The file stays available for this server. Join a voice channel first so I can play it right away."))).await.map(drop)
}

fn prefix(key: &str) -> String {
    format!("{}__", key.replace('/', "-"))
}

pub(super) async fn linked(root: &Path, scope: &str, key: &str) -> Option<PathBuf> {
    let dir = root.join(scope);
    if dir.is_symlink() || !valid_key(key) {
        return None;
    }
    let prefix = prefix(key);
    let mut entries = fs::read_dir(dir).await.ok()?;
    while let Ok(Some(entry)) = entries.next_entry().await {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(&prefix)
            && name.ends_with(".ogg")
            && entry.file_type().await.is_ok_and(|t| t.is_file())
        {
            return Some(entry.path());
        }
    }
    None
}

pub(super) fn safe_title(filename: &str) -> String {
    let stem = filename.rsplit_once('.').map_or(filename, |(stem, _)| stem);
    let name: String = stem
        .chars()
        .filter(|c| c.is_alphanumeric() || " -_()".contains(*c))
        .take(48)
        .collect();
    if name.trim().is_empty() {
        tr("Audio").into()
    } else {
        name.trim().into()
    }
}

fn cdn(raw: &str) -> bool {
    reqwest::Url::parse(raw).is_ok_and(|u| {
        u.scheme() == "https"
            && u.host_str() == Some("cdn.discordapp.com")
            && u.port().is_none()
            && u.username().is_empty()
            && u.password().is_none()
            && u.path().starts_with("/attachments/")
    })
}

pub(super) async fn download(a: &Attachment) -> Result<Vec<u8>, String> {
    let error = tr("Discord-Datei nicht verfügbar. Bitte erneut hochladen.");
    if !cdn(&a.url) || a.size == 0 || u64::from(a.size) > MAX {
        return Err(tr("Bitte eine Discord-Datei bis 25 MiB auswählen.").into());
    }
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(45))
        .build()
        .map_err(|_| error)?;
    let mut response = client
        .get(&a.url)
        .send()
        .await
        .map_err(|_| error)?
        .error_for_status()
        .map_err(|_| error)?;
    if !response.status().is_success() {
        return Err(error.into());
    }
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| error)? {
        if data.len() + chunk.len() > a.size as usize {
            return Err(error.into());
        }
        data.extend_from_slice(&chunk);
    }
    if data.len() != a.size as usize {
        return Err(error.into());
    }
    Ok(data)
}

async fn save(a: &Attachment, scope: &str, binding: Option<&str>) -> Result<PathBuf, String> {
    let _permit = UPLOAD
        .try_acquire()
        .map_err(|_| tr("Ein Upload läuft. Versuche es gleich erneut."))?;
    let ext = a
        .filename
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    if !library::EXTENSIONS.contains(&ext.as_str()) {
        return Err(
            tr("Bitte Audio oder Video hochladen, z. B. MP3, WAV, FLAC, MP4 oder WebM.").into(),
        );
    }
    let root = library::root();
    let dir = root.join(scope);
    let error = tr("Der Musikordner ist nicht beschreibbar.");
    fs::create_dir_all(&dir).await.map_err(|_| error)?;
    if dir.is_symlink() {
        return Err(error.into());
    }
    let mut entries = fs::read_dir(&dir).await.map_err(|_| error)?;
    let mut bytes = 0;
    while let Some(entry) = entries.next_entry().await.map_err(|_| error)? {
        bytes += entry.metadata().await.map_err(|_| error)?.len();
    }
    if bytes > 768 * 1024 * 1024 {
        return Err(tr("Musikspeicher voll. Bitte wende dich an den Bot-Betreiber.").into());
    }
    if let Some(id) = binding {
        if !valid_key(id) {
            return Err(tr("Ungültige Zuordnung.").into());
        }
        if linked(&root, scope, id).await.is_some() {
            return Err(tr("Dieser Link ist schon belegt. Nutze /play.").into());
        }
    }
    let id = uuid::Uuid::new_v4().to_string();
    let target = dir.join(format!(
        "{}{}.ogg",
        prefix(binding.unwrap_or(&id)),
        safe_title(&a.filename)
    ));
    let data = download(a).await?;
    let source = dir.join(format!("{id}.part"));
    fs::write(&source, data).await.map_err(|_| error)?;
    let result = search::transcode(&source, &target).await;
    let _ = fs::remove_file(source).await;
    result?;
    Ok(target)
}

pub(super) async fn handle(
    ctx: &Context,
    cmd: &CommandInteraction,
    req: &Request<'_>,
) -> serenity::Result<()> {
    cmd.defer_ephemeral(ctx).await?;
    if let Err(text) = req.check(super::Task::Add, &[]) {
        return req.say(ctx, text).await;
    }
    let opts = cmd.data.options();
    let Some(file) = opts.iter().find_map(|o| match o.value {
        ResolvedValue::Attachment(a) => Some(a),
        _ => None,
    }) else {
        return req.say(ctx, tr("Bitte eine Datei auswählen.")).await;
    };
    let raw = super::str_arg(&opts, "link");
    let owner = (
        ctx.cache.current_user().id,
        req.guild,
        req.channel_id,
        req.user,
    );
    let binding = if raw.is_empty() {
        PENDING
            .lock()
            .unwrap()
            .get(&owner)
            .filter(|(start, _)| start.elapsed() < TTL)
            .map(|(_, s)| s.clone())
    } else {
        let Some(item) =
            super::parse_url(raw).and_then(|url| library::identify(&url).ok().flatten())
        else {
            return req
                .say(
                    ctx,
                    tr("Bitte einen einzelnen YouTube- oder Spotify-Link angeben."),
                )
                .await;
        };
        Some(item.key())
    };
    let path = match save(file, &req.scope(ctx), binding.as_deref()).await {
        Ok(path) => path,
        Err(e) => return req.say(ctx, e).await,
    };
    PENDING.lock().unwrap().remove(&owner);
    let name = shorten(&safe_title(&file.filename), 48);
    let title = format!("`{name}`");
    if let Some(channel) = req.user_channel(ctx) {
        let entry = super::player::local(&path);
        let track = super::Titled::new(Audio::File(path), title, entry);
        return req.enqueue(ctx, channel, track, "").await.map(drop);
    }
    req.say(
        ctx,
        say!(
            "{title} gespeichert. Suche in /menu nach `{name}`, sobald du im Sprachkanal bist."
                | "{title} saved. Search for `{name}` in /menu once you're in a voice channel."
        ),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn upload_names_and_hosts() {
        assert_eq!(safe_title("../../Pfad: Test?.mp4"), "Pfad Test");
        assert!(cdn(
            "https://cdn.discordapp.com/attachments/1/2/file.mp3?ex=1"
        ));
        assert!(!cdn(
            "https://cdn.discordapp.com.example.org/attachments/file.mp3"
        ));
        assert!(!valid_key("youtube/../../x"));
        assert!(valid_key("youtube/Abc_123-456"));
    }
    #[tokio::test]
    async fn links_are_server_scoped() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let id = "youtube/Abc_123-456";
        let a = scope(UserId::new(1), GuildId::new(1));
        let b = scope(UserId::new(1), GuildId::new(2));
        fs::create_dir_all(root.join(&a)).await.unwrap();
        let file = root.join(&a).join(format!("{}Titel.ogg", prefix(id)));
        fs::write(&file, b"x").await.unwrap();
        assert_eq!(linked(&root, &a, id).await, Some(file));
        assert_eq!(linked(&root, &b, id).await, None);
        fs::remove_dir_all(root).await.unwrap();
    }
}
