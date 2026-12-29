//! Verschluesselter Weg fuer Dateien, die jemand im Dashboard selbst auswaehlt.
//!
//! Der Browser verschluesselt mit einem Schluessel, den es nur fuer diese eine Datei gibt:
//! ECDH mit P-256, HKDF mit SHA-256, dann AES-256-GCM. Unterwegs liegt der Inhalt damit auch
//! dort nicht offen, wo ein Proxy HTTPS schon ausgepackt hat und Anfragen mitschreibt.
//!
//! HTTPS ersetzt das nicht: Wer Antworten des Servers veraendern kann, tauscht auch den
//! Schluessel oder das Skript aus. Die Gegenseite steht in `web/upload.js`.

use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use ring::{
    aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM, NONCE_LEN},
    agreement::{agree_ephemeral, EphemeralPrivateKey, UnparsedPublicKey, ECDH_P256},
    hkdf::{Salt, HKDF_SHA256},
    rand::{SecureRandom, SystemRandom},
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::manager::lock;

/// Groesste Datei.
const MAX_FILE: usize = 512 * 1024;
/// Reicht fuer den ganzen Umschlag, base64 macht aus drei Bytes vier.
pub(super) const MAX_BODY: usize = 704 * 1024;
/// So lange gilt eine Aufgabe. Auch das Hochladen muss in dieser Zeit fertig sein.
const VALID: Duration = Duration::from_secs(2 * 60);
const MAX_OPEN: usize = 256;
/// Mehrere offene Tabs sollen gehen. Danach faellt die aelteste Aufgabe heraus.
const MAX_PER_CONTEXT: usize = 4;
const MAX_CONTEXT: usize = 256;

const VERSION: u8 = 1;
/// Steht genauso in `web/upload.js`.
const LABEL: &str = "discord-bmi upload v1";
const ID_LEN: usize = 32;
const POINT_LEN: usize = 65;
const TAG_LEN: usize = 16;

const RANDOM: &str = "Der Server konnte keinen Schlüssel erzeugen. Versuch es noch einmal.";
const FULL: &str =
    "Gerade laden zu viele gleichzeitig etwas hoch. Versuch es in zwei Minuten noch einmal.";
const SHAPE: &str =
    "Die verschlüsselte Datei kam unvollständig an. Lade die Seite neu und versuch es noch einmal.";
const TOO_BIG: &str = "Die Datei ist zu groß, erlaubt sind 512 KiB.";
const GONE: &str =
    "Das Hochladen hat zu lange gedauert oder ist schon erledigt. Wähl die Datei noch einmal aus.";
const BROKEN: &str = "Die Datei ließ sich nicht entschlüsseln. Wähl sie noch einmal aus.";
const NOT_TEXT: &str = "Die Datei ist kein Text in UTF-8.";

static VAULT: Vault = Vault(Mutex::new(Vec::new()));

/// Neue Aufgabe fuer genau eine Datei. `context` legt fest, wer sie wofuer einloesen darf, und
/// sollte deshalb Sitzung und Zweck enthalten. Der Browser erfaehrt ihn nicht.
pub(super) fn issue(context: &str) -> Result<Value, String> {
    VAULT.issue(context, Instant::now())
}

/// Entschluesselt, was `encryptUpload` im Browser geliefert hat. Jede Aufgabe gilt nur einmal,
/// auch wenn das Entschluesseln scheitert.
pub(super) fn open(context: &str, envelope: Value) -> Result<String, String> {
    VAULT.open(context, envelope, Instant::now())
}

/// Was der Browser schickt, alle Bytes in Base64url.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    version: u8,
    id: String,
    key: String,
    iv: String,
    data: String,
}

struct Pending {
    id: [u8; ID_LEN],
    context: String,
    secret: EphemeralPrivateKey,
    public: [u8; POINT_LEN],
    since: Instant,
}

/// Offene Aufgaben, die aelteste zuerst. Sie liegen nur im Arbeitsspeicher.
struct Vault(Mutex<Vec<Pending>>);

impl Vault {
    fn issue(&self, context: &str, now: Instant) -> Result<Value, String> {
        if context.is_empty() || context.len() > MAX_CONTEXT {
            return Err("Ungültiger Zweck für das Hochladen.".into());
        }
        let random = SystemRandom::new();
        let mut id = [0; ID_LEN];
        random.fill(&mut id).map_err(|_| RANDOM)?;
        let secret = EphemeralPrivateKey::generate(&ECDH_P256, &random).map_err(|_| RANDOM)?;
        let public = secret.compute_public_key().map_err(|_| RANDOM)?;
        let public: [u8; POINT_LEN] = public.as_ref().try_into().map_err(|_| RANDOM)?;

        let mut all = lock(&self.0);
        all.retain(|p| fresh(p, now));
        if all.iter().filter(|p| p.context == context).count() >= MAX_PER_CONTEXT {
            if let Some(oldest) = all.iter().position(|p| p.context == context) {
                all.remove(oldest);
            }
        }
        // Fremde Aufgaben bleiben, sonst koennte einer allen anderen das Hochladen verderben.
        if all.len() >= MAX_OPEN {
            return Err(FULL.into());
        }
        all.push(Pending {
            id,
            context: context.to_owned(),
            secret,
            public,
            since: now,
        });
        Ok(json!({
            "version": VERSION,
            "id": URL_SAFE_NO_PAD.encode(id),
            "key": URL_SAFE_NO_PAD.encode(public),
            "max": MAX_FILE,
            "seconds": VALID.as_secs(),
        }))
    }

    fn open(&self, context: &str, envelope: Value, now: Instant) -> Result<String, String> {
        let envelope: Envelope = serde_json::from_value(envelope).map_err(|_| SHAPE)?;
        if envelope.version != VERSION {
            return Err(SHAPE.into());
        }
        // Vor dem Auspacken, damit niemand mit riesigen Angaben Speicher belegt.
        if envelope.data.len() > (MAX_FILE + TAG_LEN).div_ceil(3) * 4 {
            return Err(TOO_BIG.into());
        }
        let id: [u8; ID_LEN] = fixed(&envelope.id)?;
        let theirs: [u8; POINT_LEN] = fixed(&envelope.key)?;
        let iv: [u8; NONCE_LEN] = fixed(&envelope.iv)?;
        let mut data = URL_SAFE_NO_PAD.decode(&envelope.data).map_err(|_| SHAPE)?;
        drop(envelope);
        if data.len() > MAX_FILE + TAG_LEN {
            return Err(TOO_BIG.into());
        }
        if data.len() < TAG_LEN {
            return Err(SHAPE.into());
        }

        // Ab hier ist die Aufgabe verbraucht. Zwei gleichzeitige Versuche bekommen sie nie beide.
        let pending = self.take(context, &id, now).ok_or(GONE)?;
        let bound = transcript(&id, &pending.public, &theirs);
        let theirs = UnparsedPublicKey::new(&ECDH_P256, theirs);
        let key = agree_ephemeral(pending.secret, &theirs, |shared| {
            derive(shared, &id, &bound)
        })
        .ok()
        .flatten()
        .ok_or(BROKEN)?;
        let nonce = Nonce::assume_unique_for_key(iv);
        let length = key
            .open_in_place(nonce, Aad::from(&bound), &mut data)
            .map_err(|_| BROKEN)?
            .len();
        data.truncate(length);
        let mut text = String::from_utf8(data).map_err(|_| NOT_TEXT)?;
        // Manche Editoren setzen eine Marke davor. `file.text()` im Browser laesst sie auch weg.
        if text.starts_with('\u{feff}') {
            text.remove(0);
        }
        Ok(text)
    }

    /// Fuer einen fremden Zweck bleibt die Aufgabe liegen und sieht aus, als gaebe es sie nicht.
    fn take(&self, context: &str, id: &[u8; ID_LEN], now: Instant) -> Option<Pending> {
        let mut all = lock(&self.0);
        all.retain(|p| fresh(p, now));
        let place = all
            .iter()
            .position(|p| p.id == *id && p.context == context)?;
        Some(all.remove(place))
    }
}

fn fresh(pending: &Pending, now: Instant) -> bool {
    now.saturating_duration_since(pending.since) < VALID
}

fn fixed<const N: usize>(text: &str) -> Result<[u8; N], String> {
    // Erst die Laenge, damit auch hier nichts Grosses ausgepackt wird.
    if text.len() != (N * 4).div_ceil(3) {
        return Err(SHAPE.into());
    }
    let raw = URL_SAFE_NO_PAD.decode(text).map_err(|_| SHAPE)?;
    raw.try_into().map_err(|_| SHAPE.into())
}

/// Bindet den Schluessel und den Inhalt an diese Aufgabe und an beide Seiten.
fn transcript(id: &[u8], server: &[u8], browser: &[u8]) -> Vec<u8> {
    [LABEL.as_bytes(), id, server, browser].concat()
}

fn derive(shared: &[u8], id: &[u8], bound: &[u8]) -> Option<LessSafeKey> {
    let secret = Salt::new(HKDF_SHA256, id).extract(shared);
    let info = [bound];
    let key = secret.expand(&info, &AES_256_GCM).ok()?;
    Some(LessSafeKey::new(UnboundKey::from(key)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: &str = "sitzung 1, cookies";

    fn vault() -> Vault {
        Vault(Mutex::default())
    }

    fn part<const N: usize>(challenge: &Value, name: &str) -> [u8; N] {
        fixed(challenge[name].as_str().unwrap()).unwrap()
    }

    /// Dasselbe wie `encryptUpload` im Browser.
    fn seal(challenge: &Value, file: &[u8]) -> Value {
        let random = SystemRandom::new();
        let id: [u8; ID_LEN] = part(challenge, "id");
        let server: [u8; POINT_LEN] = part(challenge, "key");
        let secret = EphemeralPrivateKey::generate(&ECDH_P256, &random).unwrap();
        let public = secret.compute_public_key().unwrap();
        let bound = transcript(&id, &server, public.as_ref());
        let server = UnparsedPublicKey::new(&ECDH_P256, server);
        let key = agree_ephemeral(secret, &server, |shared| derive(shared, &id, &bound));
        let mut iv = [0; NONCE_LEN];
        random.fill(&mut iv).unwrap();
        let mut data = file.to_vec();
        let nonce = Nonce::assume_unique_for_key(iv);
        key.unwrap()
            .unwrap()
            .seal_in_place_append_tag(nonce, Aad::from(&bound), &mut data)
            .unwrap();
        json!({
            "version": VERSION,
            "id": challenge["id"],
            "key": URL_SAFE_NO_PAD.encode(public),
            "iv": URL_SAFE_NO_PAD.encode(iv),
            "data": URL_SAFE_NO_PAD.encode(data),
        })
    }

    /// Kippt ein Bit in einem Feld.
    fn flip(envelope: &Value, name: &str, at: usize) -> Value {
        let mut raw = URL_SAFE_NO_PAD
            .decode(envelope[name].as_str().unwrap())
            .unwrap();
        raw[at] ^= 1;
        let mut changed = envelope.clone();
        changed[name] = json!(URL_SAFE_NO_PAD.encode(raw));
        changed
    }

    #[test]
    fn a_file_arrives_unchanged_and_only_once() {
        let challenge = issue(HERE).unwrap();
        let original = "Grüße\r\n\tSchlüssel=1\n";
        let envelope = seal(&challenge, original.as_bytes());
        // Kurze Zeichenfolgen wie „Gr“ kommen auch in zufälligen Base64-Daten vor.
        assert!(!envelope.to_string().contains("Grüße"));
        let data = URL_SAFE_NO_PAD
            .decode(envelope["data"].as_str().unwrap())
            .unwrap();
        assert_eq!(data.len(), original.len() + TAG_LEN);
        assert_ne!(&data[..original.len()], original.as_bytes());
        let text = open(HERE, envelope.clone()).unwrap();
        assert_eq!(text, original);
        assert_eq!(open(HERE, envelope).unwrap_err(), GONE);
    }

    #[test]
    fn the_browser_does_not_learn_the_context() {
        let challenge = vault().issue(HERE, Instant::now()).unwrap();
        assert!(!challenge.to_string().contains("sitzung"));
        let fields: Vec<_> = challenge.as_object().unwrap().keys().collect();
        assert_eq!(fields.len(), 5, "{fields:?}");
    }

    #[test]
    fn another_context_gets_nothing_and_breaks_nothing() {
        let (vault, now) = (vault(), Instant::now());
        let envelope = seal(&vault.issue(HERE, now).unwrap(), b"geheim");
        for other in ["sitzung 2, cookies", "sitzung 1, anderes", ""] {
            let denied = vault.open(other, envelope.clone(), now);
            assert_eq!(denied.unwrap_err(), GONE);
        }
        assert_eq!(vault.open(HERE, envelope, now).unwrap(), "geheim");
    }

    #[test]
    fn it_ends_after_two_minutes() {
        let (vault, now) = (vault(), Instant::now());
        let early = seal(&vault.issue(HERE, now).unwrap(), b"a");
        let late = seal(&vault.issue(HERE, now).unwrap(), b"b");
        let almost = now + VALID - Duration::from_millis(1);
        assert_eq!(vault.open(HERE, early, almost).unwrap(), "a");
        assert_eq!(vault.open(HERE, late, now + VALID).unwrap_err(), GONE);
        assert!(lock(&vault.0).is_empty(), "abgelaufene sind weg");
    }

    #[test]
    fn changed_bytes_are_noticed_and_use_it_up() {
        let (vault, now) = (vault(), Instant::now());
        for (name, at) in [("data", 0), ("data", 6), ("iv", 0), ("key", 64)] {
            let envelope = seal(&vault.issue(HERE, now).unwrap(), b"geheim");
            let changed = flip(&envelope, name, at);
            assert_eq!(vault.open(HERE, changed, now).unwrap_err(), BROKEN);
            assert_eq!(vault.open(HERE, envelope, now).unwrap_err(), GONE);
        }
        // Der Umschlag passt nicht zu einer anderen Aufgabe.
        let mut envelope = seal(&vault.issue(HERE, now).unwrap(), b"geheim");
        envelope["id"] = vault.issue(HERE, now).unwrap()["id"].clone();
        assert_eq!(vault.open(HERE, envelope, now).unwrap_err(), BROKEN);
    }

    #[test]
    fn nonsense_does_not_use_it_up() {
        let (vault, now) = (vault(), Instant::now());
        let good = seal(&vault.issue(HERE, now).unwrap(), b"geheim");
        let with = |name: &str, value: Value| {
            let mut changed = good.clone();
            changed[name] = value;
            changed
        };
        let without = |name: &str| {
            let mut changed = good.clone();
            changed.as_object_mut().unwrap().remove(name);
            changed
        };
        for bad in [
            Value::Null,
            json!("geheim"),
            json!({ "text": "geheim" }),
            with("text", json!("geheim")),
            with("version", json!(2)),
            with("id", json!("AAAA")),
            with("key", json!("A".repeat(1_000_000))),
            with("iv", json!("!!!!!!!!!!!!!!!!")),
            with("data", json!("")),
            with("data", json!("A")),
            without("version"),
            without("key"),
            without("iv"),
        ] {
            assert_eq!(vault.open(HERE, bad, now).unwrap_err(), SHAPE);
        }
        assert_eq!(vault.open(HERE, good, now).unwrap(), "geheim");
    }

    #[test]
    fn size_and_encoding_are_checked() {
        let (vault, now) = (vault(), Instant::now());
        let run = |file: &[u8]| {
            let envelope = seal(&vault.issue(HERE, now).unwrap(), file);
            let size = envelope.to_string().len();
            (size, vault.open(HERE, envelope, now))
        };
        let (size, most) = run(&vec![b'a'; MAX_FILE]);
        assert_eq!(most.unwrap().len(), MAX_FILE);
        assert!(size <= MAX_BODY, "{size}");
        for more in [1, 2, 3, 1000] {
            let (_, denied) = run(&vec![b'a'; MAX_FILE + more]);
            assert_eq!(denied.unwrap_err(), TOO_BIG);
        }
        assert_eq!(run(b"").1.unwrap(), "");
        assert_eq!(run(b"\xef\xbb\xbfa").1.unwrap(), "a");
        assert_eq!(run(b"\xff\xfea\0").1.unwrap_err(), NOT_TEXT);
    }

    #[test]
    fn open_challenges_stay_few() {
        let (vault, now) = (vault(), Instant::now());
        let mine: Vec<_> = (0..=MAX_PER_CONTEXT)
            .map(|_| vault.issue(HERE, now).unwrap())
            .collect();
        assert_eq!(lock(&vault.0).len(), MAX_PER_CONTEXT);
        let oldest = vault.open(HERE, seal(&mine[0], b"a"), now);
        assert_eq!(oldest.unwrap_err(), GONE);
        for n in 0..MAX_OPEN - MAX_PER_CONTEXT {
            vault.issue(&format!("fremd {n}"), now).unwrap();
        }
        assert_eq!(vault.issue("noch einer", now).unwrap_err(), FULL);
        assert_eq!(lock(&vault.0).len(), MAX_OPEN);
        assert_eq!(vault.open(HERE, seal(&mine[1], b"b"), now).unwrap(), "b");
        assert!(vault.issue("noch einer", now + VALID).is_ok());
        assert_eq!(lock(&vault.0).len(), 1);
        assert!(vault.issue("", now).is_err());
        assert!(vault.issue(&"x".repeat(MAX_CONTEXT + 1), now).is_err());
    }

    #[test]
    fn only_one_of_many_at_once_gets_it() {
        let (vault, now) = (vault(), Instant::now());
        let envelope = seal(&vault.issue(HERE, now).unwrap(), b"geheim");
        let won = std::thread::scope(|s| {
            let all: Vec<_> = (0..8)
                .map(|_| s.spawn(|| vault.open(HERE, envelope.clone(), now).is_ok()))
                .collect();
            let won = all.into_iter().map(|t| t.join().unwrap());
            won.filter(|won| *won).count()
        });
        assert_eq!(won, 1);
    }

    #[test]
    fn the_script_uses_the_same_label_and_no_network() {
        let script = include_str!("../../web/upload.js");
        assert!(script.contains(&format!("\"{LABEL}\"")));
        for word in ["fetch(", "request(", "XMLHttpRequest", "localStorage"] {
            assert!(!script.contains(word), "{word}");
        }
    }
}
