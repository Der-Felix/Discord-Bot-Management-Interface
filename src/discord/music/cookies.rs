//! Cookies für Seiten, die eine Anmeldung verlangen.
//!
//! Aus dem Dashboard kommen sie verschlüsselt in den Musikordner, wie die Tokens. yt-dlp
//! braucht eine lesbare Datei und bekommt deshalb für jeden Lauf eine eigene Abschrift, die
//! danach verschwindet. Eine von Hand abgelegte `cookies.txt` gilt weiter, solange im
//! Dashboard nichts hinterlegt ist.

use std::{
    fs, io,
    io::Write,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use base64::{engine::general_purpose::STANDARD, Engine};

use crate::secret::Secret;

const SEALED: &str = "cookies.sealed";
const PLAIN: &str = "cookies.txt";
/// Beginn der Namen von Abschriften und halb geschriebenen Dateien.
const COPY: &str = ".cookies-";
/// yt-dlp liest die Abschrift beim Start. Was so alt ist, blieb nach einem Absturz liegen.
const OLD: Duration = Duration::from_secs(24 * 60 * 60);
pub const MAX: usize = 512 * 1024;
const HEAD: &str = "# Netscape HTTP Cookie File\n";

/// Prüft das Netscape-Format und lässt nur Zeilen mit Cookies übrig. Fehler nennen die
/// Zeile, nie ihren Inhalt.
pub fn parse(raw: &str) -> Result<String, String> {
    if raw.len() > MAX {
        return Err("Die Datei ist zu groß, erlaubt sind 512 KiB.".into());
    }
    let raw = raw.trim_start_matches('\u{feff}');
    if raw.trim_start().starts_with(['[', '{']) {
        return Err(
            "Das ist JSON. Exportiere die Cookies im Netscape-Format als cookies.txt.".into(),
        );
    }
    let mut clean = String::from(HEAD);
    let mut count = 0;
    for (line, number) in raw.lines().zip(1..) {
        // So kennzeichnen Browser Cookies, die Skripte nicht lesen dürfen.
        let hidden = line.starts_with("#HttpOnly_");
        if line.trim().is_empty() || (line.starts_with('#') && !hidden) {
            continue;
        }
        let line = cookie(line).ok_or_else(|| {
            format!("Zeile {number} ist kein Cookie. Die Datei muss im Netscape-Format sein.")
        })?;
        clean.push_str(&line);
        clean.push('\n');
        count += 1;
    }
    match count {
        0 => Err("In dieser Datei stehen keine Cookies.".into()),
        _ => Ok(clean),
    }
}

fn cookie(line: &str) -> Option<String> {
    let mut parts: Vec<&str> = line.split('\t').collect();
    let flag = |text: &str| matches!(text, "TRUE" | "FALSE");
    let [domain, all, path, secure, until, _, _] = parts[..] else {
        return None;
    };
    let host = domain.strip_prefix("#HttpOnly_").unwrap_or(domain);
    let fine = host.contains('.')
        && !host.contains(char::is_whitespace)
        && flag(all)
        && flag(secure)
        && path.starts_with('/')
        && !line.replace('\t', "").contains(char::is_control);
    if !fine {
        return None;
    }
    // Manche Erweiterungen schreiben Bruchteile, bei Cookies bis zum Schließen auch -1.
    let until = until.split('.').next().unwrap_or_default();
    parts[4] = match until {
        "" | "-1" => "0",
        _ if until.bytes().all(|b| b.is_ascii_digit()) => until,
        _ => return None,
    };
    Some(parts.join("\t"))
}

/// Nur für das eigene Konto lesbar.
fn write(file: &Path, data: &[u8]) -> io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(file)?.write_all(data)
}

fn copy(root: &Path) -> PathBuf {
    root.join(format!("{COPY}{}.txt", uuid::Uuid::new_v4()))
}

fn sweep(root: &Path, age: Duration) {
    let Ok(all) = fs::read_dir(root) else {
        return;
    };
    for entry in all.flatten() {
        let old = || {
            let changed = entry.metadata().and_then(|m| m.modified()).ok();
            changed.and_then(|at| at.elapsed().ok()).unwrap_or_default() >= age
        };
        if entry.file_name().to_string_lossy().starts_with(COPY) && old() {
            let _ = fs::remove_file(entry.path());
        }
    }
}

fn gone(done: io::Result<()>) -> io::Result<()> {
    match done {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// Seit wann Cookies hinterlegt sind, in Sekunden seit 1970.
pub fn saved(root: &Path) -> Option<u64> {
    let changed = |name| {
        let meta = fs::metadata(root.join(name)).ok();
        meta.filter(|m| m.is_file()).and_then(|m| m.modified().ok())
    };
    let at: SystemTime = changed(SEALED).or_else(|| changed(PLAIN))?;
    Some(at.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs())
}

/// Ersetzt, was bisher galt, auch eine von Hand abgelegte Datei.
pub fn save(root: &Path, raw: &str) -> Result<(), String> {
    let clean = parse(raw)?;
    let failed = "Die Cookies konnten nicht gespeichert werden. Prüfe den Musikordner.";
    let sealed = Secret::parse_long(&STANDARD.encode(clean))
        .and_then(|secret| secret.seal())
        .ok_or(failed)?;
    let store = || {
        fs::create_dir_all(root)?;
        let new = copy(root);
        let done =
            write(&new, sealed.as_bytes()).and_then(|()| fs::rename(&new, root.join(SEALED)));
        if done.is_err() {
            let _ = fs::remove_file(&new);
        }
        done?;
        gone(fs::remove_file(root.join(PLAIN)))
    };
    store().map_err(|e| {
        tracing::warn!("Cookies nicht gespeichert: {e}");
        failed.into()
    })
}

pub fn remove(root: &Path) -> Result<(), String> {
    sweep(root, Duration::ZERO);
    let done = [SEALED, PLAIN].map(|name| gone(fs::remove_file(root.join(name))));
    done.into_iter().collect::<io::Result<()>>().map_err(|e| {
        tracing::warn!("Cookies nicht gelöscht: {e}");
        "Die Cookies konnten nicht gelöscht werden. Prüfe den Musikordner.".into()
    })
}

/// Die Datei für einen Lauf von yt-dlp. Eine Abschrift verschwindet mit ihr.
pub(super) struct Jar {
    pub path: PathBuf,
    copy: bool,
}

impl Jar {
    pub fn open(root: &Path) -> Option<Self> {
        let Ok(sealed) = fs::read_to_string(root.join(SEALED)) else {
            let path = root.join(PLAIN);
            return path.is_file().then_some(Self { path, copy: false });
        };
        let secret = Secret::unseal_long(&sealed);
        let Some(text) = secret.and_then(|s| STANDARD.decode(s.expose()).ok()) else {
            tracing::warn!("Die Cookies lassen sich nicht entschlüsseln. Lade sie neu hoch.");
            return None;
        };
        sweep(root, OLD);
        let jar = Self {
            path: copy(root),
            copy: true,
        };
        write(&jar.path, &text)
            .map_err(|e| tracing::warn!("Cookies nicht nutzbar: {e}"))
            .ok()?;
        Some(jar)
    }
}

impl Drop for Jar {
    fn drop(&mut self) {
        if self.copy {
            let _ = fs::remove_file(&self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINE: &str = ".youtube.com\tTRUE\t/\tTRUE\t1893456000\tSID\tGEHEIM";

    #[test]
    fn only_the_netscape_format_passes() {
        let raw = format!(
            "\u{feff}# Kommentar\r\n\r\n{LINE}\r\n#HttpOnly_.youtube.com\tTRUE\t/\tTRUE\t1893456000.25\tA\t\r\n.a.example\tFALSE\t/x\tFALSE\t-1\tB\tc d\r\n"
        );
        assert_eq!(
            parse(&raw).unwrap(),
            format!("{HEAD}{LINE}\n#HttpOnly_.youtube.com\tTRUE\t/\tTRUE\t1893456000\tA\t\n.a.example\tFALSE\t/x\tFALSE\t0\tB\tc d\n")
        );
        for bad in [
            "",
            "# nur ein Kommentar",
            "[{\"name\": \"GEHEIM\"}]",
            "SID=GEHEIM; HSID=GEHEIM",
            &LINE.replace('\t', " "),
            &LINE.replace("TRUE", "ja"),
            &LINE.replace("1893456000", "GEHEIM"),
            &LINE.replace("GEHEIM", "GEHEIM\u{0}"),
            &format!("{LINE}\tGEHEIM"),
            &format!("{LINE}\n--exec GEHEIM"),
            &"x".repeat(MAX + 1),
        ] {
            let e = parse(bad).unwrap_err();
            assert!(!e.contains("GEHEIM"), "{e}");
        }
    }

    #[test]
    fn cookies_rest_sealed_and_copies_disappear() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        assert!(saved(&root).is_none() && Jar::open(&root).is_none());
        fs::create_dir_all(&root).unwrap();
        // Von Hand abgelegt: yt-dlp nutzt die Datei selbst, sie bleibt liegen.
        fs::write(root.join(PLAIN), "alt").unwrap();
        assert_eq!(Jar::open(&root).unwrap().path, root.join(PLAIN));
        assert!(saved(&root).is_some() && root.join(PLAIN).exists());

        assert!(save(&root, "kaputt").is_err() && root.join(PLAIN).exists());
        save(&root, LINE).unwrap();
        let names = || -> Vec<_> {
            let all = fs::read_dir(&root).unwrap().flatten();
            all.map(|e| e.file_name().into_string().unwrap()).collect()
        };
        assert_eq!(names(), [SEALED]);
        assert!(!fs::read_to_string(root.join(SEALED))
            .unwrap()
            .contains("GEHEIM"));

        let (one, two) = (Jar::open(&root).unwrap(), Jar::open(&root).unwrap());
        assert_ne!(one.path, two.path);
        assert_eq!(
            fs::read_to_string(&one.path).unwrap(),
            format!("{HEAD}{LINE}\n")
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&one.path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        drop((one, two));
        assert_eq!(names(), [SEALED]);

        // Auch was ein Absturz zurückließ, ist nach dem Löschen weg.
        std::mem::forget(Jar::open(&root).unwrap());
        assert_eq!(names().len(), 2);
        remove(&root).unwrap();
        assert!(names().is_empty() && saved(&root).is_none());
        remove(&root).unwrap();
        fs::remove_dir_all(root).unwrap();
    }
}
