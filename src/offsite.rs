//! Verschluesselte Sicherungen an einem zweiten Ort.
//!
//! Einmal am Tag geht eine Kopie der Datenbank samt Schluesseldatei an einen WebDAV-Ordner,
//! etwa in einer Nextcloud, oder in einen Ordner eines anderen Laufwerks. Lesen kann sie
//! nur, wer den Wiederherstellungsschluessel hat. Den zeigt das Dashboard genau einmal.
//!
//! Aufbau einer Datei: `MAGIC`, 32 Byte Salz, dann Stuecke von je 64 KiB, jedes fuer sich
//! verschluesselt (ChaCha20-Poly1305). Die Nummer des Stuecks und ein Zeichen fuer das
//! letzte stehen im Nonce. So faellt auf, wenn etwas fehlt, vertauscht oder veraendert ist.

use std::{
    fs::{self, File},
    io::{self, BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use ring::{aead, hkdf};
use serde::{Deserialize, Serialize};

use crate::{
    auth::{self, Auth, Denied},
    discord::kit,
    secret::Secret,
    state,
};

const MAGIC: &[u8; 16] = b"BMI-SICHERUNG-1\n";
const CHUNK: usize = 64 * 1024;
const TAG: usize = 16;
/// Ohne 0, 1, I und O, damit sich niemand verliest.
const LETTERS: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const KEY_LETTERS: usize = 32;

const SETTING: &str = "offsite";
const DAY: u64 = 86_400;
/// So oft sieht das Programm nach, ob eine Sicherung faellig ist.
const LOOK: Duration = Duration::from_secs(600);
/// Pause nach einem Fehlschlag.
const RETRY: u64 = 3600;
/// So lange ohne Erfolg, dann bekommen die Admins eine Mail.
const LATE: u64 = 2 * DAY;
const UPLOAD: Duration = Duration::from_secs(30 * 60);

/// Ordner fuer Sicherungen auf einem anderen Laufwerk. Nur der Betreiber des Servers legt
/// ihn fest, nicht das Dashboard.
pub fn folder() -> Option<PathBuf> {
    let name = std::env::var_os("DISCORD_BMI_BACKUP_DIR")?;
    (!name.is_empty()).then(|| name.into())
}

// ---------------------------------------------------------------- Verschluesselung

fn new_key() -> Result<String, Denied> {
    let mut raw = [0; KEY_LETTERS];
    let random = ring::rand::SystemRandom::new();
    ring::rand::SecureRandom::fill(&random, &mut raw).map_err(|_| Denied::Failed)?;
    // 32 Zeichen teilen 256 ohne Rest, jedes ist gleich wahrscheinlich.
    let text: Vec<_> = raw.iter().map(|b| LETTERS[usize::from(b % 32)]).collect();
    let groups = text
        .chunks(4)
        .map(|g| String::from_utf8_lossy(g).into_owned());
    Ok(groups.collect::<Vec<_>>().join("-"))
}

/// Die Zeichen eines Schluessels, egal wie er getrennt oder geschrieben ist.
fn read_key(text: &str) -> Option<Vec<u8>> {
    let clean = text
        .bytes()
        .filter(|b| !b.is_ascii_whitespace() && *b != b'-');
    let clean: Vec<_> = clean.map(|b| b.to_ascii_uppercase()).collect();
    (clean.len() == KEY_LETTERS && clean.iter().all(|b| LETTERS.contains(b))).then_some(clean)
}

struct Cipher(aead::LessSafeKey);

impl Cipher {
    fn new(key: &[u8], salt: &[u8]) -> io::Result<Self> {
        let broken = |_| io::Error::other("Schlüssel nicht nutzbar");
        let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, salt).extract(key);
        let algorithm = &aead::CHACHA20_POLY1305;
        let made = prk.expand(&[MAGIC], algorithm).map_err(broken)?;
        Ok(Self(aead::LessSafeKey::new(aead::UnboundKey::from(made))))
    }

    fn nonce(number: u64, last: bool) -> aead::Nonce {
        let mut raw = [0; 12];
        raw[..8].copy_from_slice(&number.to_be_bytes());
        raw[11] = last.into();
        aead::Nonce::assume_unique_for_key(raw)
    }

    fn seal(&self, number: u64, last: bool, data: &mut Vec<u8>) -> io::Result<()> {
        self.0
            .seal_in_place_append_tag(Self::nonce(number, last), aead::Aad::empty(), data)
            .map_err(|_| io::Error::other("Verschlüsseln nicht möglich"))
    }

    fn open<'a>(&self, number: u64, last: bool, data: &'a mut [u8]) -> io::Result<&'a [u8]> {
        self.0
            .open_in_place(Self::nonce(number, last), aead::Aad::empty(), data)
            .map(|data| &*data)
            .map_err(|_| {
                let text = "Der Schlüssel passt nicht, oder die Datei ist beschädigt.";
                io::Error::new(io::ErrorKind::InvalidData, text)
            })
    }
}

/// Liest, bis `size` Byte da sind oder nichts mehr kommt.
fn fill(from: &mut impl Read, size: usize) -> io::Result<Vec<u8>> {
    let mut data = Vec::with_capacity(size + TAG);
    from.take(size as u64).read_to_end(&mut data)?;
    Ok(data)
}

fn encrypt(key: &[u8], from: impl Read, mut to: impl Write) -> io::Result<()> {
    let mut salt = [0; 32];
    let random = ring::rand::SystemRandom::new();
    ring::rand::SecureRandom::fill(&random, &mut salt)
        .map_err(|_| io::Error::other("Keine Zufallszahlen"))?;
    let cipher = Cipher::new(key, &salt)?;
    to.write_all(MAGIC)?;
    to.write_all(&salt)?;
    let mut from = from;
    let mut chunk = fill(&mut from, CHUNK)?;
    for number in 0.. {
        let next = fill(&mut from, CHUNK)?;
        let last = next.is_empty();
        cipher.seal(number, last, &mut chunk)?;
        to.write_all(&chunk)?;
        if last {
            break;
        }
        chunk = next;
    }
    to.flush()
}

fn decrypt(key: &[u8], mut from: impl Read, mut to: impl Write) -> io::Result<()> {
    let mut head = [0; 48];
    let foreign = |_| io::Error::other("Das ist keine Sicherung dieses Programms.");
    from.read_exact(&mut head).map_err(foreign)?;
    if head[..16] != MAGIC[..] {
        return Err(io::Error::other(
            "Das ist keine Sicherung dieses Programms.",
        ));
    }
    let cipher = Cipher::new(key, &head[16..])?;
    let mut chunk = fill(&mut from, CHUNK + TAG)?;
    for number in 0.. {
        let next = fill(&mut from, CHUNK + TAG)?;
        let last = next.is_empty();
        to.write_all(cipher.open(number, last, &mut chunk)?)?;
        if last {
            break;
        }
        chunk = next;
    }
    to.flush()
}

/// Verschluesselt den Stand in `file` nach `target`: erst die Schluesseldatei mit ihrer
/// Laenge davor, dann die Datenbank.
fn pack(key: &[u8], file: &Path, own_key: &[u8], target: &Path) -> io::Result<()> {
    let plain = target.with_extension("tmp");
    let done = state::snapshot(file, &plain)
        .map_err(io::Error::other)
        .and_then(|()| {
            let length = (own_key.len() as u32).to_be_bytes();
            let db = BufReader::new(File::open(&plain)?);
            let all = length.chain(own_key).chain(db);
            encrypt(key, all, BufWriter::new(File::create(target)?))
        });
    // Unverschluesselt darf nichts liegen bleiben.
    let _ = fs::remove_file(&plain);
    done
}

/// Die Schluesseldatei fuer Tokens. Unter Windows schuetzt sie das Benutzerkonto, dort
/// gibt es keine Datei.
fn own_key() -> io::Result<Vec<u8>> {
    if cfg!(windows) {
        return Ok(vec![]);
    }
    match fs::read(state::key_path()) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(vec![]),
        other => other,
    }
}

/// Holt eine Sicherung zurueck. `Some` ist die Schluesseldatei darin.
fn unpack(key: &str, from: &Path, target: &Path) -> io::Result<Option<Vec<u8>>> {
    let key = read_key(key).ok_or_else(|| {
        io::Error::other("Der Schlüssel besteht aus 32 Buchstaben und Ziffern in acht Gruppen.")
    })?;
    // Reste einer alten Datenbank wuerde SQLite sonst in die neue einspielen.
    for end in ["", "-wal", "-shm"] {
        let old = beside(target, end);
        if old.exists() {
            let text = format!("{old:?} gibt es schon. Verschiebe die Datei zuerst.");
            return Err(io::Error::other(text));
        }
    }
    let temp = beside(target, ".neu");
    let run = || {
        let mut made = private_file(&temp)?;
        decrypt(&key, BufReader::new(File::open(from)?), &mut made)?;
        made.sync_all()?;
        drop(made);
        // Den Schluessel vorn abtrennen.
        let mut all = File::open(&temp)?;
        let mut length = [0; 4];
        all.read_exact(&mut length)?;
        let own = fill(&mut all, (u32::from_be_bytes(length) as usize).min(4096))?;
        let db = beside(target, ".db-neu");
        let mut made = private_file(&db)?;
        io::copy(&mut all, &mut made)?;
        made.sync_all()?;
        drop((all, made));
        let checked = state::is_intact(&db).map_err(io::Error::other);
        match checked.and_then(|()| fs::rename(&db, target)) {
            Ok(()) => Ok((!own.is_empty()).then_some(own)),
            Err(e) => {
                let _ = fs::remove_file(&db);
                Err(e)
            }
        }
    };
    let done = run();
    let _ = fs::remove_file(&temp);
    done
}

fn beside(file: &Path, end: &str) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(end);
    name.into()
}

fn private_file(path: &Path) -> io::Result<File> {
    let mut options = fs::OpenOptions::new();
    options.read(true).write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

/// Fuer den Aufruf mit `wiederherstellen DATEI`.
pub fn restore(from: &Path, key: &str) -> Result<String, String> {
    let target = state::path();
    let own = unpack(key, from, &target).map_err(|e| e.to_string())?;
    let text = format!("Die Sicherung liegt jetzt in {target:?}.\n");
    let Some(own) = own.filter(|_| cfg!(not(windows))) else {
        return Ok(text
            + "Starte das Programm und trag die Tokens und Schlüssel der Bots neu ein. \
               Sie ließen sich nur auf dem alten Gerät lesen.");
    };
    let file = state::key_path();
    let write = || match fs::read(&file) {
        Ok(old) if old == own => Ok(()),
        Ok(_) => Err(io::Error::other(
            "Es gibt sie schon. Verschiebe sie zuerst.",
        )),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let mut made = private_file(&file)?;
            made.write_all(&own)?;
            made.sync_all()
        }
        Err(e) => Err(e),
    };
    if let Err(e) = write() {
        // Ohne den passenden Schluessel waeren alle Tokens unlesbar.
        let _ = fs::remove_file(&target);
        return Err(format!("Die Schlüsseldatei {file:?}: {e}"));
    }
    Ok(text + "Starte das Programm jetzt wie gewohnt.")
}

// ---------------------------------------------------------------- Ziel und Zeitplan

/// Gespeichert in der Datenbank, die Geheimnisse darin verschluesselt.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    /// Leer: nur in den Ordner auf dem Server.
    url: String,
    user: String,
    password: Option<String>,
    key: String,
    /// Letzter Erfolg und letzter Versuch.
    done: Option<u64>,
    tried: Option<u64>,
    error: Option<String>,
    since: u64,
    /// Wann zuletzt eine Mail ueber Fehlschlaege hinausging.
    warned: Option<u64>,
}

/// Was das Dashboard zeigt. Passwort und Schluessel bleiben auf dem Server.
#[derive(Debug, Default, PartialEq, Serialize)]
pub struct View {
    pub on: bool,
    pub url: String,
    pub user: String,
    pub password: bool,
    pub folder: bool,
    pub done: Option<u64>,
    pub error: Option<String>,
}

// Absichtlich kein `Debug`: enthaelt ein Passwort im Klartext.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct New {
    pub url: String,
    pub user: String,
    /// Fehlt, wenn das gespeicherte bleiben soll.
    pub password: Option<String>,
}

pub struct Offsite {
    auth: Arc<auth::Auth>,
    file: PathBuf,
    folder: Option<PathBuf>,
    /// Im Test spricht der nachgemachte Server kein HTTPS.
    https: bool,
    /// Immer nur eine Sicherung auf einmal.
    busy: tokio::sync::Mutex<()>,
}

fn invalid<T>(text: impl Into<String>) -> Result<T, Denied> {
    Err(Denied::Invalid(text.into()))
}

/// Dateien heissen nach dem Tag des Monats. So bleiben von selbst hoechstens 31, und keine
/// ist aelter als einen Monat.
fn file_name(now: u64) -> String {
    let (day, ..) = kit::date((now as i64 + kit::berlin(now)) / DAY as i64);
    format!("discord-bmi-{day:02}.bmi")
}

impl Offsite {
    pub fn new(auth: Arc<Auth>, file: PathBuf, folder: Option<PathBuf>) -> Arc<Self> {
        Arc::new(Self {
            auth,
            file,
            folder,
            https: true,
            busy: Default::default(),
        })
    }

    async fn saved(&self) -> Result<Option<Saved>, Denied> {
        self.auth.setting(SETTING).await
    }

    pub async fn view(&self) -> Result<View, Denied> {
        let folder = self.folder.is_some();
        Ok(match self.saved().await? {
            Some(s) => View {
                on: true,
                url: s.url,
                user: s.user,
                password: s.password.is_some(),
                folder,
                done: s.done,
                error: s.error,
            },
            None => View {
                folder,
                ..View::default()
            },
        })
    }

    /// Alter der letzten Sicherung in Sekunden. `None`: nicht eingerichtet.
    pub async fn age(&self) -> Result<Option<u64>, Denied> {
        let saved = self.saved().await?;
        Ok(saved.map(|s| kit::now().saturating_sub(s.done.unwrap_or(s.since))))
    }

    /// Richtet das Ziel ein und sichert zur Probe sofort. `Some` ist der neue Schluessel,
    /// ihn gibt es nur dieses eine Mal zu sehen.
    pub async fn set_up(&self, new: New) -> Result<Option<String>, Denied> {
        let old = self.saved().await?;
        let url = new.url.trim().trim_end_matches('/').to_owned();
        if url.is_empty() && self.folder.is_none() {
            return invalid("Trag die Adresse eines WebDAV-Ordners ein.");
        }
        if !url.is_empty() {
            let parsed = reqwest::Url::parse(&url).ok();
            let fits = |u: &reqwest::Url| {
                (u.scheme() == "https" || !self.https)
                    && u.has_host()
                    && u.username().is_empty()
                    && u.password().is_none()
                    && u.query().is_none()
                    && u.fragment().is_none()
            };
            if url.len() > 500 || !parsed.as_ref().is_some_and(fits) {
                return invalid(
                    "Die Adresse muss mit https:// beginnen und ohne Zugangsdaten auskommen.",
                );
            }
        }
        let same = old.as_ref().filter(|o| o.url == url);
        let password = match (new.password.filter(|p| !p.is_empty()), same) {
            (Some(raw), _) => {
                let secret = Secret::parse_password(&raw);
                let Some(secret) = secret else {
                    return invalid("Dieses Passwort ist nicht möglich.");
                };
                Some(secret.seal().ok_or(Denied::Failed)?)
            }
            // An eine andere Adresse geht das alte Passwort nicht.
            (None, Some(old)) => old.password.clone(),
            (None, None) => None,
        };
        let user = new.user.trim().to_owned();
        if user.chars().count() > 200 || user.contains(':') || user.chars().any(char::is_control) {
            return invalid("Dieser Benutzername ist nicht möglich.");
        }
        let (key, shown) = match &old {
            Some(old) => (old.key.clone(), None),
            None => {
                let key = new_key()?;
                let secret = Secret::parse_password(&key).ok_or(Denied::Failed)?;
                (secret.seal().ok_or(Denied::Failed)?, Some(key))
            }
        };
        let mut saved = Saved {
            url,
            user,
            password,
            key,
            since: kit::now(),
            ..Saved::default()
        };
        let _busy = self.busy.lock().await;
        if let Err(text) = self.copy(&saved).await {
            return invalid(text);
        }
        saved.done = Some(kit::now());
        saved.tried = saved.done;
        self.auth.set_setting(SETTING, Some(&saved)).await?;
        Ok(shown)
    }

    /// Hoert auf. Was schon am zweiten Ort liegt, bleibt dort.
    pub async fn stop(&self) -> Result<(), Denied> {
        let _busy = self.busy.lock().await;
        self.auth.set_setting::<Saved>(SETTING, None).await
    }

    /// Sichert jetzt gleich.
    pub async fn run_now(&self) -> Result<(), Denied> {
        self.back_up(kit::now()).await
    }

    async fn back_up(&self, now: u64) -> Result<(), Denied> {
        let _busy = self.busy.lock().await;
        let Some(mut saved) = self.saved().await? else {
            return invalid("Richte zuerst einen zweiten Ort ein.");
        };
        let done = self.copy(&saved).await;
        saved.tried = Some(now);
        saved.error = done.as_ref().err().cloned();
        if done.is_ok() {
            saved.done = Some(now);
            saved.warned = None;
        }
        self.auth.set_setting(SETTING, Some(&saved)).await?;
        done.or_else(invalid)
    }

    /// Einmal am Tag, solange das Programm laeuft.
    pub async fn run(self: Arc<Self>) {
        loop {
            tokio::time::sleep(LOOK).await;
            if let Err(e) = self.look(kit::now()).await {
                tracing::warn!("Die Sicherung an den zweiten Ort ist fehlgeschlagen: {e:?}");
            }
        }
    }

    async fn look(&self, now: u64) -> Result<(), Denied> {
        let Some(saved) = self.saved().await? else {
            return Ok(());
        };
        let long_ago = |at: Option<u64>, time| at.is_none_or(|at| at + time <= now);
        if !long_ago(saved.done, DAY - RETRY) || !long_ago(saved.tried, RETRY) {
            return Ok(());
        }
        let done = self.back_up(now).await;
        if done.is_err() {
            let late = saved.done.unwrap_or(saved.since) + LATE <= now;
            if late && long_ago(saved.warned, DAY) {
                if let Some(mut saved) = self.saved().await? {
                    let why = saved.error.clone().unwrap_or_default();
                    let text = format!(
                        "Seit mehr als zwei Tagen kommt keine Sicherung mehr am zweiten Ort an.\n\n\
                         Grund: {why}\n\nPrüfe die Einstellungen im Dashboard unter „Verwaltung“, \
                         „Sicherung“."
                    );
                    let subject = "Sicherung fehlgeschlagen";
                    self.auth.report_outage("", subject, &text).await;
                    saved.warned = Some(now);
                    self.auth.set_setting(SETTING, Some(&saved)).await?;
                }
            }
        }
        done
    }

    /// Der Fehler ist ein Satz fuer das Dashboard.
    async fn copy(&self, saved: &Saved) -> Result<(), String> {
        let unreadable =
            "Die gespeicherten Zugangsdaten sind nicht lesbar. Richte den Ort neu ein.";
        let secret = |sealed: &str| Secret::unseal_password(sealed).ok_or(unreadable);
        let key = read_key(secret(&saved.key)?.expose()).ok_or(unreadable)?;
        let password = saved.password.as_deref().map(secret).transpose()?;
        let file = self.file.clone();
        let packed = beside(&file, ".auslagern");
        let target = packed.clone();
        let made = tokio::task::spawn_blocking(move || {
            let own = own_key()?;
            private_file(&target)?;
            pack(&key, &file, &own, &target)
        });
        let made = made.await.unwrap_or_else(|e| Err(io::Error::other(e)));
        let done = match made {
            Ok(()) => self.deliver(saved, password.as_ref(), &packed).await,
            Err(e) => Err(format!("Die Sicherung ließ sich nicht erstellen: {e}")),
        };
        let _ = tokio::fs::remove_file(&packed).await;
        done
    }

    async fn deliver(
        &self,
        saved: &Saved,
        password: Option<&Secret>,
        packed: &Path,
    ) -> Result<(), String> {
        let name = file_name(kit::now());
        if let Some(folder) = &self.folder {
            let target = folder.join(&name);
            let temp = folder.join(format!("{name}.tmp"));
            let write = async {
                tokio::fs::copy(packed, &temp).await?;
                tokio::fs::File::options()
                    .write(true)
                    .open(&temp)
                    .await?
                    .sync_all()
                    .await?;
                tokio::fs::rename(&temp, &target).await
            };
            write
                .await
                .map_err(|e| format!("Der Ordner auf dem Server ist nicht beschreibbar: {e}"))?;
        }
        if saved.url.is_empty() {
            return Ok(());
        }
        let broken = |_| "Die Datei ist nicht lesbar.".to_owned();
        let body = tokio::fs::File::open(packed).await.map_err(broken)?;
        let length = body.metadata().await.map_err(broken)?.len();
        let unreachable = || "Der zweite Ort ist nicht erreichbar.".to_owned();
        let client = reqwest::Client::builder()
            .https_only(self.https)
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(20))
            .timeout(UPLOAD)
            .build()
            .map_err(|_| unreachable())?;
        let mut request = client
            .put(format!("{}/{name}", saved.url))
            .header("content-type", "application/octet-stream")
            .header("content-length", length)
            .body(body);
        if !saved.user.is_empty() || password.is_some() {
            request = request.basic_auth(&saved.user, password.map(Secret::expose));
        }
        let status = request.send().await.map_err(|_| unreachable())?.status();
        match status.as_u16() {
            200..=299 => Ok(()),
            401 | 403 => Err("Der zweite Ort lehnt Benutzername oder Passwort ab.".into()),
            404 | 405 | 409 => Err("Diesen Ordner gibt es am zweiten Ort nicht.".into()),
            413 | 507 => Err("Am zweiten Ort ist nicht genug Platz.".into()),
            301 | 302 | 307 | 308 => {
                Err("Die Adresse leitet weiter. Trag die endgültige Adresse ein.".into())
            }
            code => Err(format!("Der zweite Ort antwortet mit Fehler {code}.")),
        }
    }
}

#[cfg(test)]
mod tests;
