//! Bildkarten für Ränge und Begrüßungen, gezeichnet mit FFmpeg.

use std::{path::PathBuf, process::Stdio, sync::Once, time::Duration};

use tokio::{fs, process::Command, sync::Semaphore};

use super::{music::search::ffmpeg, shorten};

const FONTS: [&str; 7] = [
    "C:/Windows/Fonts/segoeuib.ttf",
    "C:/Windows/Fonts/arialbd.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
    "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
    "/Library/Fonts/Arial Bold.ttf",
];
const MAX_AVATAR: usize = 8 * 1024 * 1024;
/// Viele gleichzeitige Karten sollen die Musik nicht ausbremsen.
static SLOTS: Semaphore = Semaphore::const_new(2);

pub struct Card {
    pub avatar: Option<String>,
    pub title: String,
    pub right: String,
    pub lines: Vec<String>,
    /// Fortschritt von 0 bis 1.
    pub bar: Option<f32>,
}

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

async fn avatar(url: &str) -> Option<Vec<u8>> {
    // Discord liefert Bilder nur von diesem Server aus.
    let url = url.strip_prefix("https://cdn.discordapp.com/")?;
    let url = format!("https://cdn.discordapp.com/{url}").replace(".gif", ".png");
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(8))
        .build()
        .ok()?;
    let mut response = client.get(url).send().await.ok()?.error_for_status().ok()?;
    let mut data = vec![];
    while let Some(part) = response.chunk().await.ok()? {
        data.extend_from_slice(&part);
        if data.len() > MAX_AVATAR {
            return None;
        }
    }
    Some(data)
}

fn text(file: &str, font: &str, size: u32, colour: &str, x: &str, y: u32) -> String {
    let font = font.replace(':', "\\:");
    format!("drawtext=fontfile='{font}':textfile={file}:expansion=none:fontsize={size}:fontcolor={colour}:x={x}:y={y}")
}

/// PNG der Karte; `None`, wenn FFmpeg oder eine Schriftart fehlt. Im Protokoll steht das nur
/// einmal, sonst käme es bei jeder Begrüßung wieder.
pub async fn render(card: &Card) -> Option<Vec<u8>> {
    static TOLD: Once = Once::new();
    let png = draw(card).await;
    if png.is_none() {
        TOLD.call_once(|| {
            tracing::warn!(
                "Bildkarten lassen sich nicht zeichnen, stattdessen kommt nur Text. Dafür \
                 braucht es FFmpeg mit dem Filter „drawtext“ und eine Schriftart. Unter macOS \
                 hilft „brew install ffmpeg-full“."
            )
        });
    }
    png
}

async fn draw(card: &Card) -> Option<Vec<u8>> {
    let font = FONTS.iter().find(|f| std::path::Path::new(f).is_file())?;
    let _slot = SLOTS.acquire().await.ok()?;
    let folder = std::env::temp_dir().join(format!("discord-bmi-{}", uuid::Uuid::new_v4()));
    fs::create_dir(&folder).await.ok()?;
    let folder = Folder(folder);
    let picture = match &card.avatar {
        Some(url) => avatar(url).await,
        None => None,
    };

    let mut chain = vec![];
    let left = if picture.is_some() { 280 } else { 50 };
    let mut texts = vec![
        (shorten(&card.title, 24), 40, "white", left.to_string(), 50),
        (
            card.right.clone(),
            28,
            "0x8ab4ff",
            "w-tw-45".to_owned(),
            118,
        ),
    ];
    for (i, line) in card.lines.iter().take(2).enumerate() {
        let y = if i == 0 { 120 } else { 222 };
        texts.push((shorten(line, 48), 24, "0xb8bcc8", left.to_string(), y));
    }
    for (i, (content, size, colour, x, y)) in texts.iter().enumerate() {
        let file = format!("t{i}");
        fs::write(folder.0.join(&file), content).await.ok()?;
        chain.push(text(&file, font, *size, colour, x, *y));
    }
    if let Some(part) = card.bar {
        let width = 934 - left - 45;
        let done = (width as f32 * part.clamp(0.0, 1.0)) as u32;
        chain.push(format!(
            "drawbox=x={left}:y=170:w={width}:h=30:color=0x3a3d4a:t=fill"
        ));
        // Breite 0 heißt bei `drawbox` volle Breite.
        if done > 0 {
            chain.push(format!(
                "drawbox=x={left}:y=170:w={done}:h=30:color=0x5865f2:t=fill"
            ));
        }
    }
    let chain = chain.join(",");
    let mut cmd = Command::new(ffmpeg());
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    cmd.current_dir(&folder.0)
        .args(["-f", "lavfi", "-i", "color=c=0x1b1d26:s=934x282:d=1"]);
    let filter = match picture {
        Some(data) => {
            fs::write(folder.0.join("avatar"), data).await.ok()?;
            cmd.args(["-i", "avatar"]);
            let circle =
                "geq=r='r(X,Y)':g='g(X,Y)':b='b(X,Y)':a='if(lte(hypot(X-100,Y-100),99),255,0)'";
            format!("[1:v]scale=200:200,format=rgba,{circle}[a];[0:v][a]overlay=40:41,{chain}")
        }
        None => format!("[0:v]{chain}"),
    };
    cmd.args(["-filter_complex", &filter])
        .args(["-frames:v", "1", "-y", "card.png"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let run = tokio::time::timeout(Duration::from_secs(15), cmd.status());
    if !run.await.ok()?.ok()?.success() {
        return None;
    }
    fs::read(folder.0.join("card.png")).await.ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "braucht ffmpeg und eine Schriftart"]
    async fn card_is_drawn_with_any_name() {
        let card = Card {
            avatar: None,
            title: "It's 100%: \\ %{pts}, Ärger".into(),
            right: "Level 12   #3".into(),
            lines: vec!["40 / 100 XP".into(), "Zeile zwei".into()],
            bar: Some(0.4),
        };
        let png = render(&card).await.unwrap();
        assert!(png.starts_with(b"\x89PNG"));
        if let Some(path) = std::env::var_os("DISCORD_BMI_CARD") {
            std::fs::write(path, png).unwrap();
        }
    }
}
