//! Cookies für Seiten, die eine Anmeldung verlangen.
//!
//! Aus dem Dashboard kommen sie verschlüsselt in den Musikordner, wie die Tokens. yt-dlp
//! braucht eine lesbare Datei und bekommt deshalb für jeden Lauf eine eigene Abschrift, die
//! danach verschwindet. Eine von Hand abgelegte `cookies.txt` gilt weiter, solange im
//! Dashboard nichts hinterlegt ist.
//!
//! Neben den Cookies für alle gibt es eigene je Bot und je Server. Es gilt immer genau eine
//! Ablage: die des Servers, sonst die des Bots, sonst der Musikordner. Was damit geladen
//! wird, bleibt in derselben Ablage, damit kein anderer Server Inhalte dieses Kontos sieht.
//!
//! Statt eigener Cookies kann in einer Ablage ein Verweis auf eine Anmeldung aus einem Konto
//! des Dashboards liegen, siehe `logins`. Geladene Titel bleiben auch dann in der Ablage.

use std::{
    fs, io,
    io::Write,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use serenity::all::GuildId;
use uuid::Uuid;

use super::{logins, sources::DIR};
use crate::secret::Secret;

const SEALED: &str = "cookies.sealed";
const PLAIN: &str = "cookies.txt";
/// Nummer der Anmeldung, die in einer Ablage gilt. Hat Vorrang vor eigenen Cookies.
const LINK: &str = "cookies.login";
/// Was YouTube zuletzt von den Cookies hielt.
const HEALTH: &str = "cookies.state";
/// Beginn der Namen von Abschriften und halb geschriebenen Dateien.
const COPY: &str = ".cookies-";
/// yt-dlp liest die Abschrift beim Start. Was so alt ist, blieb nach einem Absturz liegen.
const OLD: Duration = Duration::from_secs(24 * 60 * 60);
pub const MAX: usize = 512 * 1024;
const HEAD: &str = "# Netscape HTTP Cookie File\n";
/// Darin je Bot ein Ordner und in dem je Server einer.
const SCOPES: &str = ".bots";
/// Eigener Zwischenspeicher von yt-dlp in einem Bereich, er kann Angaben zum Konto enthalten.
const TOOL_CACHE: &str = ".yt-dlp";

/// Eigener Bereich eines Bots oder eines seiner Server. Legt nichts an.
pub(crate) fn scoped(root: &Path, bot: Uuid, guild: Option<u64>) -> PathBuf {
    let dir = root.join(SCOPES).join(bot.to_string());
    match guild {
        Some(guild) => dir.join(guild.to_string()),
        None => dir,
    }
}

/// Der Musikordner, in dem ein Bereich oder eine Anmeldung liegt. `None`, wenn `dir` keins ist.
fn base(dir: &Path) -> Option<&Path> {
    let mut above = dir.ancestors().skip(1).take(2);
    let ours = |name: &std::ffi::OsStr| name == SCOPES || name == logins::FOLDER;
    let scopes = above.find(|d| d.file_name().is_some_and(ours));
    scopes.and_then(Path::parent)
}

/// Alle Bereiche von Bots und Servern, die es als Ordner gibt.
pub(super) fn scopes(root: &Path) -> Vec<(Uuid, Option<u64>)> {
    let name = |dir: &Path| dir.file_name()?.to_str().map(str::to_owned);
    let bots = folders(&root.join(SCOPES)).into_iter().filter_map(|dir| {
        let bot = Uuid::parse_str(&name(&dir)?).ok()?;
        Some((dir, bot))
    });
    bots.flat_map(|(dir, bot)| {
        let guilds = folders(&dir).into_iter();
        let guilds = guilds.filter_map(|dir| name(&dir)?.parse().ok());
        let guilds: Vec<u64> = guilds.collect();
        let guilds = guilds.into_iter().map(move |guild| (bot, Some(guild)));
        [(bot, None)].into_iter().chain(guilds)
    })
    .collect()
}

pub(super) fn folders(dir: &Path) -> Vec<PathBuf> {
    let all = fs::read_dir(dir).into_iter().flatten().flatten();
    all.filter(|e| {
        let hidden = e.file_name().to_string_lossy().starts_with('.');
        !hidden && e.file_type().is_ok_and(|t| t.is_dir())
    })
    .map(|e| e.path())
    .collect()
}

/// Alle Ordner mit geladenen Titeln, gleich aus welcher Ablage gefragt wird. Sie teilen
/// sich nur die Obergrenze für den Speicherplatz.
pub(super) fn caches(home: &Path) -> Vec<PathBuf> {
    let root = base(home).unwrap_or(home);
    let bots = folders(&root.join(SCOPES));
    let guilds = bots.iter().flat_map(|bot| folders(bot));
    let all = [root.to_owned()].into_iter().chain(guilds);
    let all: Vec<_> = all.chain(bots.iter().cloned()).collect();
    all.iter().map(|dir| dir.join(DIR)).collect()
}

/// Ordner für den Zwischenspeicher von yt-dlp. Im Musikordner gilt der übliche.
pub(super) fn tool_cache(home: &Path) -> Option<PathBuf> {
    base(home).map(|_| home.join(TOOL_CACHE))
}

/// Die Anmeldung, auf die eine Ablage verweist. Ein unlesbarer Verweis nennt eine, die es
/// nicht gibt: Dann gilt keine, und keine andere Ablage springt unbemerkt ein.
pub(crate) fn linked(dir: &Path) -> Option<Uuid> {
    match fs::read_to_string(dir.join(LINK)) {
        Ok(text) => Some(Uuid::parse_str(text.trim()).unwrap_or_default()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(_) => Some(Uuid::nil()),
    }
}

/// Wo die Cookies einer Ablage wirklich liegen.
fn source(dir: &Path) -> PathBuf {
    match linked(dir) {
        Some(login) => logins::folder(base(dir).unwrap_or(dir), login),
        None => dir.to_owned(),
    }
}

/// Lässt in einer Ablage eine Anmeldung aus einem Konto gelten. Ersetzt, was bisher galt.
pub(super) fn link(dir: &Path, login: Uuid) -> io::Result<()> {
    if linked(dir) == Some(login) {
        return Ok(());
    }
    fs::create_dir_all(dir)?;
    replace(dir, LINK, login.to_string().as_bytes())?;
    if base(dir).is_some() {
        // Darin stehen Angaben zum bisherigen Konto.
        gone(fs::remove_dir_all(dir.join(TOOL_CACHE)))?;
    }
    for name in [SEALED, PLAIN, HEALTH] {
        gone(fs::remove_file(dir.join(name)))?;
    }
    Ok(())
}

/// Mit wessen Cookies ein Titel geladen wurde. Mehr als die Ebene verlässt den Bot nicht.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub(in crate::discord) enum Login {
    Server,
    Bot,
    /// Die Cookies für alle Bots.
    Global,
    None,
}

/// Für wen geladen wird. Ohne Angaben gelten die Cookies für alle.
#[derive(Clone, Copy, Debug, Default)]
pub(in crate::discord) struct Owner {
    bot: Option<Uuid>,
    guild: Option<u64>,
}

impl Owner {
    pub fn new(bot: &str, guild: GuildId) -> Self {
        Self {
            bot: Uuid::parse_str(bot).ok(),
            guild: Some(guild.get()),
        }
    }

    /// Wessen Anmeldung in der Ablage `home` liegt, siehe `home`.
    pub fn login(self, root: &Path, home: &Path) -> Login {
        if saved(home).is_none() {
            return Login::None;
        }
        let is = |guild| self.bot.is_some_and(|bot| scoped(root, bot, guild) == home);
        match self.guild {
            Some(guild) if is(Some(guild)) => Login::Server,
            _ if is(None) => Login::Bot,
            _ => Login::Global,
        }
    }

    /// Die Ablage, die gerade gilt. Lassen sich ihre Cookies nicht lesen, springt keine
    /// andere ein, sonst liefe die Anfrage unbemerkt über ein fremdes Konto.
    pub fn home(self, root: &Path) -> PathBuf {
        let own = |guild| Some(scoped(root, self.bot?, guild));
        let guild = self.guild.and_then(|guild| own(Some(guild)));
        let mut all = guild.into_iter().chain(own(None));
        all.find(|dir| saved(dir).is_some())
            .unwrap_or_else(|| root.to_owned())
    }
}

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

/// Schreibt erst daneben, damit nie eine halbe Datei gilt.
pub(super) fn replace(dir: &Path, name: &str, data: &[u8]) -> io::Result<()> {
    let new = copy(dir);
    let done = write(&new, data).and_then(|()| fs::rename(&new, dir.join(name)));
    if done.is_err() {
        let _ = fs::remove_file(&new);
    }
    done
}

fn copy(root: &Path) -> PathBuf {
    root.join(format!("{COPY}{}.txt", Uuid::new_v4()))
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
    // Ein Verweis zählt immer, auch wenn es die Anmeldung nicht mehr gibt, siehe `linked`.
    let far = linked(root).and_then(|_| stamp(&source(root)));
    let own = || changed(SEALED).or_else(|| changed(PLAIN));
    let at: SystemTime = far.or_else(|| changed(LINK)).or_else(own)?;
    Some(seconds(at))
}

fn seconds(at: SystemTime) -> u64 {
    at.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

/// Wann die Cookies in genau diesem Ordner zuletzt geschrieben wurden.
fn stamp(dir: &Path) -> Option<SystemTime> {
    let changed = |name| fs::metadata(dir.join(name)).ok()?.modified().ok();
    changed(SEALED).or_else(|| changed(PLAIN))
}

/// Warum YouTube eine Anmeldung ablehnt.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Why {
    /// Sie gilt nicht mehr. Meist hat der Browser sie erneuert.
    Expired,
    /// YouTube verlangt trotz der Cookies eine Anmeldung.
    Refused,
}

/// Was YouTube zuletzt von einer Anmeldung hielt, Zeiten in Sekunden seit 1970.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Health {
    /// Zuletzt ohne Einwand benutzt.
    pub ok: Option<u64>,
    /// Seit wann und warum sie nicht mehr gilt.
    pub bad: Option<(u64, Why)>,
    /// Wann zuletzt jemand davon erfahren hat.
    pub told: Option<u64>,
}

/// Öfter muss niemand wissen, dass eine Anmeldung noch gilt.
const RECENT: u64 = 10 * 60;
/// So lange kommt nach einer Warnung keine weitere zur selben Anmeldung.
const QUIET: u64 = 24 * 60 * 60;

impl Health {
    /// Ob die Warnung noch niemanden erreicht hat.
    pub fn is_news(&self, now: u64) -> bool {
        let told = self.told.unwrap_or_default();
        let since = self.bad.map(|(since, _)| since);
        since.is_some_and(|since| since > told) && now.saturating_sub(told) >= QUIET
    }
}

/// Der Stand der Anmeldung, die in einer Ablage liegt oder auf die sie verweist.
pub(crate) fn health(dir: &Path) -> Health {
    let text = fs::read_to_string(source(dir).join(HEALTH)).unwrap_or_default();
    serde_json::from_str(&text).unwrap_or_default()
}

fn note(dir: &Path, health: &Health) {
    let text = serde_json::to_vec(health).unwrap_or_default();
    if let Err(e) = replace(dir, HEALTH, &text) {
        tracing::warn!("Der Stand der Anmeldung ließ sich nicht festhalten: {e}");
    }
}

#[cfg(test)]
pub(crate) fn reject(dir: &Path, why: Why) {
    assert!(Jar::open(dir).unwrap().judge(Some(why)));
}

/// Merkt sich, dass jemand von der Ablehnung weiß.
pub(crate) fn told(dir: &Path) {
    let health = health(dir);
    let told = Some(seconds(SystemTime::now()));
    note(&source(dir), &Health { told, ..health });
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
        replace(root, SEALED, sealed.as_bytes())?;
        // Der bisherige Stand galt den alten Cookies.
        for name in [PLAIN, LINK, HEALTH] {
            gone(fs::remove_file(root.join(name)))?;
        }
        Ok(())
    };
    store().map_err(|e: io::Error| {
        tracing::warn!("Cookies nicht gespeichert: {e}");
        failed.into()
    })
}

/// In einem eigenen Bereich verschwindet auch, was mit den Cookies geladen wurde.
pub fn remove(root: &Path) -> Result<(), String> {
    sweep(root, Duration::ZERO);
    let done = [LINK, SEALED, PLAIN, HEALTH].map(|name| gone(fs::remove_file(root.join(name))));
    if base(root).is_some() {
        for name in [DIR, TOOL_CACHE] {
            if let Err(e) = gone(fs::remove_dir_all(root.join(name))) {
                tracing::warn!("Geladene Titel nicht gelöscht: {e}");
            }
        }
        // Gelingt nur, wenn nichts mehr darin liegt, etwa Bereiche der Server.
        let _ = fs::remove_dir(root);
    }
    done.into_iter().collect::<io::Result<()>>().map_err(|e| {
        tracing::warn!("Cookies nicht gelöscht: {e}");
        "Die Cookies konnten nicht gelöscht werden. Prüfe den Musikordner.".into()
    })
}

/// Löscht alles zu einem Bot, auch die Bereiche seiner Server.
pub(crate) fn remove_bot(root: &Path, bot: Uuid) -> Result<(), String> {
    wipe(&scoped(root, bot, None))
}

/// Löscht den Bereich eines Servers, den der Bot verlassen hat.
pub(super) fn remove_guild(root: &Path, owner: Owner) -> Result<(), String> {
    match (owner.bot, owner.guild) {
        (Some(bot), Some(guild)) => wipe(&scoped(root, bot, Some(guild))),
        _ => Ok(()),
    }
}

fn wipe(dir: &Path) -> Result<(), String> {
    // Zuerst überall die Cookies. Eine noch offene Musikdatei kann den Rest aufhalten.
    for dir in folders(dir).iter().map(PathBuf::as_path).chain([dir]) {
        // Der Grund steht dann schon im Protokoll, es zählt, ob am Ende alles weg ist.
        let _ = remove(dir);
    }
    gone(fs::remove_dir_all(dir)).map_err(|e| {
        tracing::warn!("Bereich für Cookies nicht gelöscht: {e}");
        "Die Cookies konnten nicht vollständig gelöscht werden. Prüfe den Musikordner.".into()
    })
}

/// Die Datei für einen Lauf von yt-dlp. Eine Abschrift verschwindet mit ihr.
pub(super) struct Jar {
    pub path: PathBuf,
    copy: bool,
    /// Der Ordner der Cookies und von wann sie waren.
    from: (PathBuf, Option<SystemTime>),
    /// Ob darin überhaupt eine Anmeldung bei YouTube steckt.
    pub youtube: bool,
}

impl Jar {
    pub fn open(home: &Path) -> Option<Self> {
        let root = &source(home);
        let from = (root.clone(), stamp(root));
        // Daran erkennt auch yt-dlp, ob jemand angemeldet ist.
        let signed_in = |text: &str| text.contains("\tLOGIN_INFO\t");
        let Ok(sealed) = fs::read_to_string(root.join(SEALED)) else {
            let path = root.join(PLAIN);
            return path.is_file().then(|| Self {
                youtube: signed_in(&fs::read_to_string(&path).unwrap_or_default()),
                path,
                copy: false,
                from,
            });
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
            from,
            youtube: signed_in(&String::from_utf8_lossy(&text)),
        };
        write(&jar.path, &text)
            .map_err(|e| tracing::warn!("Cookies nicht nutzbar: {e}"))
            .ok()?;
        Some(jar)
    }

    /// Hält fest, ob YouTube die Anmeldung angenommen hat. `true`: Sie gilt seit eben nicht mehr.
    pub fn judge(&self, bad: Option<Why>) -> bool {
        let (dir, stamp_then) = &self.from;
        // Seit dem Start können neue Cookies gekommen sein, für die das nicht gilt.
        // Eine von Hand abgelegte Datei schreibt yt-dlp dagegen selbst neu.
        if !self.youtube || self.copy && stamp(dir) != *stamp_then {
            return false;
        }
        let (old, now) = (health(dir), seconds(SystemTime::now()));
        let new = match (bad, old.bad) {
            (Some(_), Some(_)) => return false,
            (Some(why), None) => Health {
                bad: Some((now, why)),
                ..old
            },
            (None, None) if old.ok.is_some_and(|at| at + RECENT > now) => return false,
            (None, _) => Health {
                ok: Some(now),
                bad: None,
                ..old
            },
        };
        note(dir, &new);
        bad.is_some()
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
        let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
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

    #[test]
    fn a_rejected_login_is_remembered_until_new_cookies_come() {
        let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
        // Ohne Anmeldung bei YouTube gibt es nichts zu beurteilen.
        save(&root, LINE).unwrap();
        assert!(!Jar::open(&root).unwrap().judge(Some(Why::Expired)));
        assert_eq!(health(&root), Health::default());

        let signed_in = LINE.replace("SID", "LOGIN_INFO");
        save(&root, &signed_in).unwrap();
        let jar = Jar::open(&root).unwrap();
        assert!(!jar.judge(None));
        assert!(health(&root).ok.is_some() && health(&root).bad.is_none());
        assert!(jar.judge(Some(Why::Expired)) && !jar.judge(Some(Why::Refused)));
        let (since, why) = health(&root).bad.unwrap();
        assert_eq!(why, Why::Expired);
        assert!(health(&root).is_news(since));
        told(&root);
        assert!(!health(&root).is_news(since + QUIET * 2));
        // Geht sie wieder, ist alles gut. Bricht sie gleich darauf erneut weg, bleibt es ruhig.
        jar.judge(None);
        assert!(health(&root).bad.is_none());
        let again = Health {
            bad: Some((since + 60, Why::Refused)),
            ..health(&root)
        };
        assert!(!again.is_news(since + 60) && again.is_news(since + 60 + QUIET));

        // Ein Lauf mit den alten Cookies sagt nichts über die neuen.
        std::thread::sleep(Duration::from_millis(20));
        save(&root, &signed_in).unwrap();
        assert_eq!(health(&root), Health::default());
        assert!(!jar.judge(Some(Why::Expired)));
        assert_eq!(health(&root), Health::default());
        drop(jar);
        remove(&root).unwrap();
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
        fs::remove_dir_all(root).unwrap();
    }

    const BOT: Uuid = Uuid::from_u128(1);
    const OTHER: Uuid = Uuid::from_u128(2);

    fn owner(bot: Uuid, guild: u64) -> Owner {
        Owner::new(&bot.to_string(), GuildId::new(guild))
    }

    #[test]
    fn the_narrowest_cookies_win_and_never_reach_others() {
        let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
        let (bot, guild) = (scoped(&root, BOT, None), scoped(&root, BOT, Some(5)));
        assert_eq!(owner(BOT, 5).home(&root), root);
        assert!(!root.exists(), "nur nachsehen legt nichts an");

        save(&guild, &LINE.replace("GEHEIM", "server")).unwrap();
        assert_eq!(owner(BOT, 5).home(&root), guild);
        // Weder andere Server noch andere Bots auf demselben Server.
        for other in [owner(BOT, 6), owner(OTHER, 5), Owner::default()] {
            assert_eq!(other.home(&root), root);
        }
        save(&root, &LINE.replace("GEHEIM", "alle")).unwrap();
        save(&bot, &LINE.replace("GEHEIM", "bot")).unwrap();
        for (owner, text) in [
            (owner(BOT, 5), "server"),
            (owner(BOT, 6), "bot"),
            (owner(OTHER, 5), "alle"),
            (Owner::default(), "alle"),
            (Owner::new("keine-uuid", GuildId::new(5)), "alle"),
        ] {
            let home = owner.home(&root);
            let jar = Jar::open(&home).unwrap();
            assert_eq!(jar.path.parent(), Some(home.as_path()));
            assert!(fs::read_to_string(&jar.path).unwrap().contains(text));
        }

        // Unlesbar ist nicht dasselbe wie nicht vorhanden.
        fs::write(guild.join(SEALED), "kaputt").unwrap();
        assert_eq!(owner(BOT, 5).home(&root), guild);
        assert!(Jar::open(&guild).is_none());

        remove(&guild).unwrap();
        assert_eq!(owner(BOT, 5).home(&root), bot);
        remove(&bot).unwrap();
        assert_eq!(owner(BOT, 5).home(&root), root);
        assert!(saved(&root).is_some());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn removing_a_scope_takes_its_downloads_but_nothing_else() {
        let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
        let scopes = [
            root.clone(),
            scoped(&root, BOT, None),
            scoped(&root, BOT, Some(5)),
            scoped(&root, BOT, Some(6)),
            scoped(&root, OTHER, Some(5)),
        ];
        for dir in &scopes {
            save(dir, LINE).unwrap();
            fs::create_dir_all(dir.join(DIR)).unwrap();
            fs::write(dir.join(DIR).join("a.ogg"), "x").unwrap();
            // Von einem Absturz übrig.
            fs::write(copy(dir), LINE).unwrap();
        }
        let [_, bot, five, six, other] = &scopes;
        let mut found = caches(five);
        found.retain(|dir| dir.exists());
        assert_eq!(found.len(), scopes.len());
        assert!(tool_cache(&root).is_none() && tool_cache(bot) != tool_cache(five));

        remove(bot).unwrap();
        assert!(!bot.join(DIR).exists() && five.join(DIR).join("a.ogg").exists());
        remove_guild(&root, owner(BOT, 5)).unwrap();
        assert!(!five.exists() && saved(six).is_some());
        remove_guild(&root, Owner::default()).unwrap();

        save(bot, LINE).unwrap();
        remove_bot(&root, BOT).unwrap();
        assert!(!bot.exists() && saved(other).is_some());
        remove_bot(&root, BOT).unwrap();

        // Im Musikordner bleiben die Titel, sie gehören nicht nur zu den Cookies.
        remove(&root).unwrap();
        assert!(saved(&root).is_none() && root.join(DIR).join("a.ogg").exists());
        assert!(saved(other).is_some());
        fs::remove_dir_all(root).unwrap();
    }
}
