//! Fremde Programme fuer die Musik: ob es sie gibt und wie alt sie sind.

use std::time::{Duration, Instant};

use serenity::all::Timestamp;

use super::{checkup::State, music};

/// So lange gilt ein Ergebnis. yt-dlp braucht zum Starten einige Sekunden.
const FRESH: Duration = Duration::from_secs(600);

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Tools {
    ffmpeg: bool,
    /// Die Nummer von yt-dlp ist ein Datum, `2026.12.08`.
    ytdlp: Option<String>,
}

/// Fragt beide, wenn das Ergebnis alt ist.
pub(crate) async fn tools() -> Tools {
    static KNOWN: tokio::sync::Mutex<Option<(Instant, Tools)>> =
        tokio::sync::Mutex::const_new(None);
    let mut known = KNOWN.lock().await;
    if let Some((_, tools)) = known.as_ref().filter(|(at, _)| at.elapsed() < FRESH) {
        return tools.clone();
    }
    let (ffmpeg, ytdlp) = tokio::join!(music::has_ffmpeg(), music::ytdlp_version());
    let tools = Tools { ffmpeg, ytdlp };
    *known = Some((Instant::now(), tools.clone()));
    tools
}

/// Tage seit 1970.
fn day(version: &str) -> Option<u64> {
    let mut parts = version.split('.');
    let mut next = |length| {
        let part = parts.next().filter(|p| p.len() == length)?;
        part.bytes().all(|b| b.is_ascii_digit()).then_some(part)
    };
    let (y, m, d) = (next(4)?, next(2)?, next(2)?);
    let at = Timestamp::parse(&format!("{y}-{m}-{d}T00:00:00Z")).ok()?;
    u64::try_from(at.unix_timestamp() / 86_400).ok()
}

impl Tools {
    /// `today` in Tagen seit 1970, `old` in Tagen.
    pub fn judge(&self, today: u64, old: u64) -> (State, String) {
        if !self.ffmpeg {
            let text = "FFmpeg fehlt. Ohne FFmpeg spielt kein Bot etwas ab. Lege es neben das Programm oder installiere es.";
            return (State::Bad, text.into());
        }
        let Some(version) = &self.ytdlp else {
            let text = "yt-dlp fehlt oder startet nicht. Hochgeladene Dateien und direkte Adressen laufen trotzdem.";
            return (State::Note, text.into());
        };
        match day(version).map(|day| today.saturating_sub(day)) {
            Some(age) if age > old => (
                State::Note,
                format!("yt-dlp {version} ist {age} Tage alt. Alte Fassungen scheitern oft an YouTube und anderen Seiten. Hol dir eine neue."),
            ),
            _ => (State::Good, format!("FFmpeg und yt-dlp {version} sind da.")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_and_missing_tools_are_named() {
        assert_eq!(day("1970.01.02"), Some(1));
        assert_eq!(day("2026.12.08.232011"), day("2026.12.08"));
        for odd in ["", "nightly", "2026.1.2", "2026.13.40", "1.2.3"] {
            assert_eq!(day(odd), None, "{odd}");
        }
        let judge = |ffmpeg, version: Option<&str>| {
            let ytdlp = version.map(str::to_owned);
            Tools { ffmpeg, ytdlp }.judge(100, 60).0
        };
        assert_eq!(judge(false, Some("1970.04.01")), State::Bad);
        assert_eq!(judge(true, None), State::Note);
        assert_eq!(judge(true, Some("1970.01.02")), State::Note);
        assert_eq!(judge(true, Some("1970.04.01")), State::Good);
        assert_eq!(judge(true, Some("nightly")), State::Good);
    }
}
