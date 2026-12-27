//! Passkeys (WebAuthn Level 3): anmelden mit Fingerabdruck, Gesicht oder PIN des Geraets.
//!
//! Der geheime Schluessel verlaesst das Geraet nie. Hier liegt nur der oeffentliche, und
//! eine Unterschrift gilt nur fuer genau diese Adresse. Eine nachgemachte Seite kann damit
//! nichts anfangen. Von welchem Hersteller ein Geraet ist, fragt das Dashboard nicht ab.

use std::{collections::HashMap, sync::Mutex};

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use ring::{hmac, signature};
use rusqlite::{Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use super::{add_session, bytes, invalid, name_of, second, sessions, Auth, Denied, Result, Who};
use crate::{discord::kit::now, manager::lock};

/// So lange darf das Bestaetigen am Geraet dauern.
const VALID: u64 = 5 * 60;
const MAX_KEYS: u32 = 20;
const MAX_NAME: usize = 40;
const MAX_ID: usize = 1023;
const MAX_USED: usize = 100_000;

/// Bits in den Angaben des Geraets.
const PRESENT: u8 = 1;
const VERIFIED: u8 = 1 << 2;
const HAS_KEY: u8 = 1 << 6;

const ES256: i64 = -7;
const EDDSA: i64 = -8;
const RS256: i64 = -257;

/// Fuer welche Adresse ein Passkey gilt.
pub struct Site {
    /// Domain ohne Port.
    pub id: String,
    /// Wie sie der Browser meldet, zum Beispiel `https://bots.example.org`.
    pub origin: String,
}

#[derive(Debug, Serialize)]
pub struct Passkey {
    pub id: String,
    pub name: String,
    /// Domain, fuer die er gilt.
    pub place: String,
    pub created: i64,
    pub used: Option<i64>,
}

/// Was der Browser beim Anlegen liefert, alles in Base64url.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewPasskey {
    pub name: String,
    pub id: String,
    pub client: String,
    pub data: String,
}

/// Was der Browser beim Anmelden liefert.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Proof {
    pub id: String,
    pub client: String,
    pub data: String,
    pub signature: String,
    #[serde(default)]
    pub user: Option<String>,
}

/// Aufgaben zum Unterschreiben. Der Server merkt sich nur die erledigten, damit niemand
/// mit vielen Anfragen den Speicher fuellt.
pub(super) struct Challenges {
    key: hmac::Key,
    used: Mutex<HashMap<Vec<u8>, u64>>,
}

impl Default for Challenges {
    fn default() -> Self {
        let key = bytes::<32>().expect("Zufall vom Betriebssystem");
        Self {
            key: hmac::Key::new(hmac::HMAC_SHA256, &key),
            used: Mutex::default(),
        }
    }
}

impl Challenges {
    fn mac(&self, purpose: &str, start: &[u8]) -> hmac::Tag {
        let mut all = start.to_vec();
        all.extend(purpose.as_bytes());
        hmac::sign(&self.key, &all)
    }

    /// Ende der Gueltigkeit, Zufall und eine Pruefsumme, die auch den Zweck festhaelt.
    fn new_for(&self, purpose: &str) -> Result<String> {
        let mut all = (now() + VALID).to_be_bytes().to_vec();
        all.extend(bytes::<16>()?);
        let mac = self.mac(purpose, &all);
        all.extend(mac.as_ref());
        Ok(URL_SAFE_NO_PAD.encode(all))
    }

    fn check(&self, purpose: &str, given: &str) -> Option<Vec<u8>> {
        let given = URL_SAFE_NO_PAD.decode(given).ok()?;
        let (start, mac) = given.split_at_checked(24)?;
        let mut all = start.to_vec();
        all.extend(purpose.as_bytes());
        hmac::verify(&self.key, &all, mac).ok()?;
        let end = u64::from_be_bytes(start[..8].try_into().ok()?);
        (end > now()).then_some(given)
    }

    /// `false`: Diese Aufgabe hat schon jemand benutzt.
    fn finish(&self, challenge: Vec<u8>) -> bool {
        let now = now();
        let mut used = lock(&self.used);
        used.retain(|_, end| *end > now);
        used.len() < MAX_USED && used.insert(challenge, now + VALID).is_none()
    }
}

/// Der Teil von CBOR, den ein oeffentlicher Schluessel braucht.
struct Reader<'a>(&'a [u8]);

enum Item<'a> {
    Number(i64),
    Bytes(&'a [u8]),
}

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(taken)
    }

    /// Art und Zahl am Anfang jedes Eintrags.
    fn head(&mut self) -> Option<(u8, u64)> {
        let first = self.take(1)?[0];
        let count = match first & 31 {
            small @ 0..=23 => return Some((first >> 5, small.into())),
            24 => 1,
            25 => 2,
            26 => 4,
            _ => return None,
        };
        let number = self.take(count)?.iter();
        let number = number.fold(0, |sum, b| sum << 8 | u64::from(*b));
        Some((first >> 5, number))
    }

    fn item(&mut self) -> Option<Item<'a>> {
        let (kind, number) = self.head()?;
        match kind {
            0 => Some(Item::Number(number.try_into().ok()?)),
            1 => Some(Item::Number(-1 - i64::try_from(number).ok()?)),
            2 => Some(Item::Bytes(self.take(number.try_into().ok()?)?)),
            _ => None,
        }
    }
}

/// Verfahren und Schluessel, wie sie `is_signed` braucht.
fn read_key(raw: &[u8]) -> Option<(i64, Vec<u8>)> {
    let mut reader = Reader(raw);
    let (5, count @ 1..=16) = reader.head()? else {
        return None;
    };
    let mut numbers = HashMap::new();
    let mut parts = HashMap::new();
    for _ in 0..count {
        let Item::Number(name) = reader.item()? else {
            return None;
        };
        match reader.item()? {
            Item::Number(value) => numbers.insert(name, value).map(drop),
            Item::Bytes(value) => parts.insert(name, value).map(drop),
        };
    }
    let number = |name| numbers.get(&name).copied();
    let part = |name| parts.get(&name).copied();
    let (kind, method) = (number(1)?, number(3)?);
    let key = match (kind, method, number(-1)) {
        (2, ES256, Some(1)) => {
            let (x, y) = (part(-2)?, part(-3)?);
            if (x.len(), y.len()) != (32, 32) {
                return None;
            }
            [&[4], x, y].concat()
        }
        (1, EDDSA, Some(6)) => part(-2).filter(|x| x.len() == 32)?.to_vec(),
        (3, RS256, None) => {
            let (n, e) = (part(-1)?, part(-2)?);
            if !(256..=1024).contains(&n.len()) || !(1..=8).contains(&e.len()) {
                return None;
            }
            [&(n.len() as u16).to_be_bytes(), n, e].concat()
        }
        _ => return None,
    };
    Some((method, key))
}

fn is_signed(method: i64, key: &[u8], message: &[u8], mark: &[u8]) -> bool {
    use signature::{UnparsedPublicKey, ECDSA_P256_SHA256_ASN1, ED25519};
    match method {
        ES256 => UnparsedPublicKey::new(&ECDSA_P256_SHA256_ASN1, key).verify(message, mark),
        EDDSA => UnparsedPublicKey::new(&ED25519, key).verify(message, mark),
        RS256 => {
            let Some((size, rest)) = key.split_first_chunk::<2>() else {
                return false;
            };
            let Some((n, e)) = rest.split_at_checked(u16::from_be_bytes(*size).into()) else {
                return false;
            };
            let key = signature::RsaPublicKeyComponents { n, e };
            key.verify(&signature::RSA_PKCS1_2048_8192_SHA256, message, mark)
        }
        _ => return false,
    }
    .is_ok()
}

/// Die Angaben des Geraets nach Kapitel 6.1 des Standards.
struct Device<'a> {
    flags: u8,
    counter: u32,
    rest: &'a [u8],
}

fn read_device<'a>(raw: &'a [u8], site: &Site) -> Option<Device<'a>> {
    let mut reader = Reader(raw);
    if reader.take(32)? != &Sha256::digest(site.id.as_bytes())[..] {
        return None;
    }
    let flags = reader.take(1)?[0];
    let counter = u32::from_be_bytes(reader.take(4)?.try_into().ok()?);
    // Ohne Fingerabdruck, Gesicht oder PIN waere es nur ein Faktor.
    (flags & PRESENT != 0 && flags & VERIFIED != 0).then_some(Device {
        flags,
        counter,
        rest: reader.0,
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Client {
    r#type: String,
    challenge: String,
    origin: String,
    #[serde(default)]
    cross_origin: bool,
}

fn decode(text: &str) -> Result<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(text).map_err(|_| refused())
}

fn refused() -> Denied {
    Denied::Invalid("Dieser Passkey passt nicht. Versuche es noch einmal.".into())
}

pub(super) fn count(db: &Connection, account: &str) -> Result<u32> {
    let mut query = db.prepare_cached("SELECT count(*) FROM passkeys WHERE account = ?1")?;
    Ok(query.query_row([account], |r| r.get(0))?)
}

impl Auth {
    /// Liest und prueft, was der Browser ueber den Vorgang sagt.
    fn read_client(&self, raw: &[u8], kind: &str, purpose: &str, site: &Site) -> Result<Vec<u8>> {
        let client: Client = serde_json::from_slice(raw).map_err(|_| refused())?;
        if client.r#type != kind || client.origin != site.origin || client.cross_origin {
            return Err(refused());
        }
        let challenge = self.passkeys.check(purpose, &client.challenge);
        challenge.ok_or_else(|| {
            Denied::Invalid("Das hat zu lange gedauert. Versuche es noch einmal.".into())
        })
    }

    pub async fn passkeys(&self, account: String) -> Result<Vec<Passkey>> {
        self.db(move |db| {
            let mut query = db.prepare_cached(
                "SELECT id, name, place, created, used FROM passkeys WHERE account = ?1
                 ORDER BY created, name",
            )?;
            let all = query.query_map([account], |r| {
                Ok(Passkey {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    place: r.get(2)?,
                    created: r.get(3)?,
                    used: r.get(4)?,
                })
            })?;
            Ok(all.collect::<rusqlite::Result<_>>()?)
        })
        .await
    }

    /// Angaben fuer `navigator.credentials.create`.
    pub async fn begin_passkey(&self, who: &Who, site: &Site) -> Result<Value> {
        let known = self.passkeys(who.id.clone()).await?;
        let known = known.into_iter().filter(|key| key.place == site.id);
        let known: Vec<_> = known
            .map(|key| json!({ "type": "public-key", "id": key.id }))
            .collect();
        let methods = [ES256, EDDSA, RS256].map(|alg| json!({ "type": "public-key", "alg": alg }));
        Ok(json!({
            "challenge": self.passkeys.new_for(&format!("neu {}", who.id))?,
            "rp": { "id": site.id, "name": "Discord Bot Management Interface" },
            "user": {
                "id": URL_SAFE_NO_PAD.encode(&who.id),
                "name": who.name,
                "displayName": who.name,
            },
            "pubKeyCredParams": methods,
            "excludeCredentials": known,
            "authenticatorSelection": {
                "residentKey": "required",
                "requireResidentKey": true,
                "userVerification": "required",
            },
            "attestation": "none",
            "timeout": VALID * 1000,
        }))
    }

    /// Liefert die Ersatzcodes, wenn das der erste zweite Faktor des Kontos ist.
    pub async fn add_passkey(
        &self,
        who: &Who,
        site: &Site,
        new: NewPasskey,
    ) -> Result<Vec<String>> {
        let name = new.name.trim().to_owned();
        let length = name.chars().count();
        if !(1..=MAX_NAME).contains(&length) || name.chars().any(char::is_control) {
            return invalid(format!("Der Name braucht 1 bis {MAX_NAME} Zeichen."));
        }
        let purpose = format!("neu {}", who.id);
        let client = decode(&new.client)?;
        let challenge = self.read_client(&client, "webauthn.create", &purpose, site)?;
        let data = decode(&new.data)?;
        let device = read_device(&data, site).ok_or_else(refused)?;
        let found = || {
            let mut reader = Reader(device.rest);
            // Zuerst die Kennung des Modells, die hier niemand braucht.
            reader.take(16)?;
            let size = u16::from_be_bytes(reader.take(2)?.try_into().ok()?);
            let id = reader.take(size.into())?;
            let (method, key) = read_key(reader.0)?;
            let ok = device.flags & HAS_KEY != 0 && (1..=MAX_ID).contains(&id.len());
            ok.then(|| (URL_SAFE_NO_PAD.encode(id), method, key))
        };
        let (id, method, key) = found().ok_or_else(refused)?;
        if id != new.id || !self.passkeys.finish(challenge) {
            return Err(refused());
        }
        let (account, place, counter) = (who.id.clone(), site.id.clone(), device.counter);
        self.change(move |tx| {
            let is_first = !second::has(tx, &account)?;
            if count(tx, &account)? >= MAX_KEYS {
                return invalid(format!("Mehr als {MAX_KEYS} Passkeys sind nicht möglich."));
            }
            let added = tx.execute(
                "INSERT INTO passkeys VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL)
                 ON CONFLICT DO NOTHING",
                (
                    id,
                    &account,
                    name,
                    place,
                    method,
                    key,
                    counter,
                    now() as i64,
                ),
            )?;
            match (added, is_first) {
                (0, _) => invalid("Diesen Passkey gibt es schon."),
                (_, true) => second::new_spares(tx, &account),
                _ => Ok(vec![]),
            }
        })
        .await
    }

    /// Liefert den Namen des Passkeys.
    pub async fn remove_passkey(&self, account: String, id: String) -> Result<String> {
        self.change(move |tx| {
            let query = "DELETE FROM passkeys WHERE id = ?1 AND account = ?2 RETURNING name";
            let name = tx.query_row(query, [&id, &account], |r| r.get(0));
            let name = name.optional()?.ok_or(Denied::Missing)?;
            second::drop_spares_if_last(tx, &account)?;
            Ok(name)
        })
        .await
    }

    /// Angaben fuer `navigator.credentials.get`. Ohne Konto waehlt das Geraet aus, was es
    /// fuer diese Adresse kennt.
    pub fn ask_for_passkey(&self, who: Option<&Who>, site: &Site) -> Result<Value> {
        Ok(json!({
            "challenge": self.passkeys.new_for(&purpose(who))?,
            "rpId": site.id,
            "userVerification": "required",
            "timeout": VALID * 1000,
        }))
    }

    /// Meldet an. Ein Passkey ist schon zwei Faktoren: das Geraet und dessen Sperre.
    pub async fn enter_with_passkey(&self, site: &Site, proof: Proof) -> Result<String> {
        self.with_passkey(None, site, proof, |tx, account| add_session(tx, account))
            .await
    }

    /// Weist ein angemeldetes Geraet erneut aus.
    pub async fn prove_with_passkey(&self, who: &Who, site: &Site, proof: Proof) -> Result<()> {
        let session = who.session.clone();
        self.with_passkey(Some(who), site, proof, move |tx, _| {
            sessions::mark_proven(tx, &session)
        })
        .await
    }

    async fn with_passkey<T: Send + 'static>(
        &self,
        who: Option<&Who>,
        site: &Site,
        proof: Proof,
        work: impl FnOnce(&Transaction, &str) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let client = decode(&proof.client)?;
        let challenge = self.read_client(&client, "webauthn.get", &purpose(who), site)?;
        let data = decode(&proof.data)?;
        let mark = decode(&proof.signature)?;
        let counter = read_device(&data, site).ok_or_else(refused)?.counter;

        let (id, place) = (proof.id, site.id.clone());
        let known = id.clone();
        let query = "SELECT account, kind, key FROM passkeys WHERE id = ?1 AND place = ?2
                     AND (SELECT hash IS NOT NULL FROM accounts WHERE id = account)";
        let found = self.db(move |db| {
            let found = db.query_row(query, [known, place], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get::<_, Vec<u8>>(2)?))
            });
            Ok(found.optional()?)
        });
        let Some((account, method, key)): Option<(String, _, _)> = found.await? else {
            let text = "Diesen Passkey kennt das Dashboard nicht (mehr).";
            return invalid(text);
        };
        let user = proof.user.filter(|user| !user.is_empty());
        let same_user = user.is_none_or(|user| user == URL_SAFE_NO_PAD.encode(&account))
            && who.is_none_or(|who| who.id == account);
        let message = [&data[..], &Sha256::digest(&client)].concat();
        if !same_user || !is_signed(method, &key, &message, &mark) {
            return Err(refused());
        }
        if !self.passkeys.finish(challenge) {
            return Err(refused());
        }
        self.change(move |tx| {
            // Zaehlt ein Geraet mit, muss die Zahl steigen. Sonst gibt es eine Kopie davon.
            let done = tx.execute(
                "UPDATE passkeys SET counter = ?2, used = ?3 WHERE id = ?1
                 AND (?2 > counter OR ?2 = 0 AND counter = 0)",
                (&id, counter, now() as i64),
            )?;
            if done == 0 {
                let name = name_of(tx, &account)?;
                tracing::warn!("Ein Passkey von {name} wurde offenbar kopiert");
                return Err(refused());
            }
            work(tx, &account)
        })
        .await
    }
}

/// Eine Aufgabe zum Anmelden gilt nicht zum Bestaetigen und umgekehrt.
fn purpose(who: Option<&Who>) -> String {
    match who {
        Some(who) => format!("bestätigen {}", who.session),
        None => "anmelden".into(),
    }
}

#[cfg(test)]
mod tests {
    use ring::{
        rand::SystemRandom,
        signature::{EcdsaKeyPair, Ed25519KeyPair, KeyPair, ECDSA_P256_SHA256_ASN1_SIGNING},
    };

    use super::*;

    const PASSWORD: &str = "ein langes Passwort";

    fn site() -> Site {
        Site {
            id: "bots.example.org".into(),
            origin: "https://bots.example.org".into(),
        }
    }

    enum Pair {
        Curve(EcdsaKeyPair),
        Edwards(Ed25519KeyPair),
    }

    /// Ein nachgemachtes Geraet. Die Felder lassen sich zum Faelschen veraendern.
    struct Phone {
        id: Vec<u8>,
        pair: Pair,
        rp: String,
        origin: String,
        flags: u8,
        counter: u32,
    }

    impl Phone {
        fn new(edwards: bool) -> Self {
            let random = SystemRandom::new();
            let pair = match edwards {
                true => {
                    let raw = Ed25519KeyPair::generate_pkcs8(&random).unwrap();
                    Pair::Edwards(Ed25519KeyPair::from_pkcs8(raw.as_ref()).unwrap())
                }
                false => {
                    let kind = &ECDSA_P256_SHA256_ASN1_SIGNING;
                    let raw = EcdsaKeyPair::generate_pkcs8(kind, &random).unwrap();
                    Pair::Curve(EcdsaKeyPair::from_pkcs8(kind, raw.as_ref(), &random).unwrap())
                }
            };
            Self {
                id: bytes::<16>().unwrap().to_vec(),
                pair,
                rp: site().id,
                origin: site().origin,
                flags: PRESENT | VERIFIED,
                counter: 0,
            }
        }

        fn data(&self, more: u8) -> Vec<u8> {
            let mut all = Sha256::digest(self.rp.as_bytes()).to_vec();
            all.push(self.flags | more);
            all.extend(self.counter.to_be_bytes());
            all
        }

        fn client(&self, kind: &str, options: &Value) -> Vec<u8> {
            let all = json!({"type": kind, "challenge": options["challenge"],
                "origin": self.origin, "crossOrigin": false, "neu": 1});
            all.to_string().into_bytes()
        }

        fn create(&self, options: &Value) -> NewPasskey {
            let mut data = self.data(HAS_KEY);
            data.extend([0; 16]);
            data.extend((self.id.len() as u16).to_be_bytes());
            data.extend(&self.id);
            match &self.pair {
                Pair::Curve(pair) => {
                    let point = pair.public_key().as_ref();
                    data.extend([0xA5, 1, 2, 3, 0x26, 0x20, 1, 0x21, 0x58, 32]);
                    data.extend(&point[1..33]);
                    data.extend([0x22, 0x58, 32]);
                    data.extend(&point[33..]);
                }
                Pair::Edwards(pair) => {
                    data.extend([0xA4, 1, 1, 3, 0x27, 0x20, 6, 0x21, 0x58, 32]);
                    data.extend(pair.public_key().as_ref());
                }
            }
            NewPasskey {
                name: "Handy".into(),
                id: URL_SAFE_NO_PAD.encode(&self.id),
                client: URL_SAFE_NO_PAD.encode(self.client("webauthn.create", options)),
                data: URL_SAFE_NO_PAD.encode(data),
            }
        }

        fn sign(&self, options: &Value) -> Proof {
            let (client, data) = (self.client("webauthn.get", options), self.data(0));
            let message = [&data[..], &Sha256::digest(&client)].concat();
            let mark = match &self.pair {
                Pair::Curve(pair) => {
                    let mark = pair.sign(&SystemRandom::new(), &message).unwrap();
                    mark.as_ref().to_vec()
                }
                Pair::Edwards(pair) => pair.sign(&message).as_ref().to_vec(),
            };
            Proof {
                id: URL_SAFE_NO_PAD.encode(&self.id),
                client: URL_SAFE_NO_PAD.encode(client),
                data: URL_SAFE_NO_PAD.encode(data),
                signature: URL_SAFE_NO_PAD.encode(mark),
                user: None,
            }
        }
    }

    async fn who(auth: &Auth, token: &str) -> Who {
        auth.who(token.into(), None).await.unwrap().unwrap().0
    }

    async fn with_phone(edwards: bool) -> (Auth, Who, Phone, Vec<String>) {
        let auth = Auth::in_memory();
        let token = auth.set_up("Chef".into(), PASSWORD.into()).await.unwrap();
        let me = who(&auth, &token).await;
        let phone = Phone::new(edwards);
        let options = auth.begin_passkey(&me, &site()).await.unwrap();
        let place = site();
        let spares = auth.add_passkey(&me, &place, phone.create(&options));
        let spares = spares.await.unwrap();
        (auth, me, phone, spares)
    }

    #[tokio::test]
    async fn a_passkey_signs_in_and_replaces_the_second_factor() {
        for edwards in [false, true] {
            let (auth, me, phone, spares) = with_phone(edwards).await;
            assert_eq!(spares.len(), 10);
            let proof = phone.sign(&auth.ask_for_passkey(None, &site()).unwrap());
            let token = auth.enter_with_passkey(&site(), proof.clone()).await;
            assert_eq!(who(&auth, &token.unwrap()).await.id, me.id);
            // Dieselbe Antwort gilt kein zweites Mal.
            assert!(auth.enter_with_passkey(&site(), proof).await.is_err());

            // Das Passwort allein reicht jetzt nicht mehr, mit Ersatzcode schon.
            let enter = |code| auth.sign_in("a", "Chef".into(), PASSWORD.into(), code);
            assert_eq!(enter(None).await, Err(Denied::Second));
            let guess = enter(Some("123456".into())).await;
            assert_eq!(guess, Err(Denied::Code));
            enter(Some(spares[0].clone())).await.unwrap();

            let id = auth.passkeys(me.id.clone()).await.unwrap().remove(0).id;
            let foreign = auth.remove_passkey("fremd".into(), id.clone()).await;
            assert_eq!(foreign, Err(Denied::Missing));
            auth.remove_passkey(me.id.clone(), id).await.unwrap();
            enter(None).await.unwrap();
            let proof = phone.sign(&auth.ask_for_passkey(None, &site()).unwrap());
            assert!(auth.enter_with_passkey(&site(), proof).await.is_err());
        }
    }

    #[tokio::test]
    async fn forged_answers_are_refused() {
        let (auth, me, mut phone, _) = with_phone(false).await;
        let ask = || auth.ask_for_passkey(None, &site()).unwrap();
        let enter = |proof| async { auth.enter_with_passkey(&site(), proof).await.is_ok() };

        // Eine nachgemachte Seite, eine fremde Domain, kein Fingerabdruck.
        phone.origin = "https://bots.example.org.evil.test".into();
        assert!(!enter(phone.sign(&ask())).await);
        phone.origin = site().origin;
        phone.rp = "evil.test".into();
        assert!(!enter(phone.sign(&ask())).await);
        phone.rp = site().id;
        phone.flags = PRESENT;
        assert!(!enter(phone.sign(&ask())).await);
        phone.flags |= VERIFIED;

        // Ein anderes Geraet, das sich fuer dieses ausgibt.
        let mut other = Phone::new(false);
        other.id = phone.id.clone();
        assert!(!enter(other.sign(&ask())).await);
        // Eine selbst ausgedachte oder fuer etwas anderes gedachte Aufgabe.
        let own = json!({"challenge": URL_SAFE_NO_PAD.encode([7; 56])});
        assert!(!enter(phone.sign(&own)).await);
        let confirm = auth.ask_for_passkey(Some(&me), &site()).unwrap();
        assert!(!enter(phone.sign(&confirm)).await);
        assert!(auth
            .prove_with_passkey(&me, &site(), phone.sign(&ask()))
            .await
            .is_err());
        auth.prove_with_passkey(&me, &site(), phone.sign(&confirm))
            .await
            .unwrap();
        // Veraenderte Angaben passen nicht mehr zur Unterschrift.
        let mut proof = phone.sign(&ask());
        let mut data = URL_SAFE_NO_PAD.decode(&proof.data).unwrap();
        *data.last_mut().unwrap() = 9;
        proof.data = URL_SAFE_NO_PAD.encode(data);
        assert!(!enter(proof).await);
        let mut proof = phone.sign(&ask());
        proof.user = Some(URL_SAFE_NO_PAD.encode("jemand"));
        assert!(!enter(proof).await);

        // Eine Kopie des Geraets faellt am Zaehler auf.
        phone.counter = 5;
        assert!(enter(phone.sign(&ask())).await);
        assert!(!enter(phone.sign(&ask())).await);
        phone.counter = 6;
        assert!(enter(phone.sign(&ask())).await);
    }

    #[test]
    fn broken_keys_do_not_crash() {
        let mut good = vec![0xA5, 1, 2, 3, 0x26, 0x20, 1, 0x21, 0x58, 32];
        good.extend([1; 32]);
        good.extend([0x22, 0x58, 32]);
        good.extend([2; 32]);
        assert!(read_key(&good).is_some());
        for end in 0..good.len() {
            assert!(read_key(&good[..end]).is_none(), "{end}");
        }
        for at in 0..good.len() {
            for value in [0, 0x1B, 0x5B, 0x7F, 0xFF] {
                let mut bad = good.clone();
                bad[at] = value;
                let _ = read_key(&bad);
            }
        }
        // Eine Laenge, die nicht in den Speicher passt.
        assert!(read_key(&[0xA1, 1, 0x5A, 0xFF, 0xFF, 0xFF, 0xFF]).is_none());
        assert!(!is_signed(RS256, &[1], b"x", b"y"));
        assert!(!is_signed(RS256, &[1, 0, 3], b"x", b"y"));
    }
}
