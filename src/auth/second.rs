//! Zwei-Faktor-Anmeldung: sechsstellige Codes aus einer App (RFC 6238) und
//! Ersatzcodes, die je einmal gelten.

use hmac::{Hmac, Mac};
use rusqlite::{Connection, OptionalExtension, Transaction};
use serde::Serialize;
use sha1::Sha1;

use super::{add_session, bytes, id, invalid, name_of, passkey, Auth, Denied, Result};
use crate::{discord::kit::now, qr, secret::Secret};

pub const SCHEMA: &str = "
CREATE TABLE second (
    account TEXT PRIMARY KEY REFERENCES accounts (id) ON DELETE CASCADE,
    secret TEXT NOT NULL,
    active INTEGER NOT NULL,
    step INTEGER NOT NULL
) STRICT;
CREATE TABLE spares (
    account TEXT NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    id TEXT NOT NULL,
    PRIMARY KEY (account, id)
) STRICT, WITHOUT ROWID;
CREATE TABLE policy (second INTEGER NOT NULL) STRICT;
INSERT INTO policy VALUES (0);
";

/// So lange gilt ein Code. Einer davor und danach zaehlt auch, falls eine Uhr falsch geht.
const STEP: u64 = 30;
const SPARES: usize = 10;
const LETTERS: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
const ISSUER: &str = "Discord%20BMI";

/// Was die App zum Einrichten braucht. Danach zeigt es niemand mehr an.
#[derive(Serialize)]
pub struct Setup {
    /// Zum Abtippen, in Vierergruppen.
    pub secret: String,
    pub uri: String,
    /// Zeichnung fuer ein SVG mit 45 Kaestchen je Seite.
    pub qr: String,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Second {
    pub active: bool,
    /// Uebrige Ersatzcodes.
    pub spares: u32,
    /// Ein Admin verlangt es von allen.
    pub required: bool,
}

/// Fuenf Bit je Zeichen, wie es die Apps erwarten.
fn base32(bytes: &[u8]) -> String {
    let bits = bytes
        .iter()
        .flat_map(|b| (0..8).rev().map(move |i| b >> i & 1));
    let bits: Vec<u8> = bits.collect();
    let letters = bits.chunks(5).map(|five| {
        let value = five.iter().fold(0, |sum, bit| sum << 1 | bit) << (5 - five.len());
        LETTERS[value as usize] as char
    });
    letters.collect()
}

fn from_base32(text: &str) -> Option<Vec<u8>> {
    let mut bits = vec![];
    for letter in text.bytes() {
        let value = LETTERS.iter().position(|l| *l == letter)?;
        bits.extend((0..5).rev().map(|i| (value >> i & 1) as u8));
    }
    let bytes = bits.as_chunks::<8>().0.iter();
    Some(
        bytes
            .map(|b| b.iter().fold(0, |sum, bit| sum << 1 | bit))
            .collect(),
    )
}

fn code(secret: &[u8], step: u64) -> u32 {
    let mut mac = Hmac::<Sha1>::new_from_slice(secret).expect("jede Länge ist erlaubt");
    mac.update(&step.to_be_bytes());
    let hash = mac.finalize().into_bytes();
    let start = (hash[19] & 15) as usize;
    let part = [
        hash[start],
        hash[start + 1],
        hash[start + 2],
        hash[start + 3],
    ];
    (u32::from_be_bytes(part) & 0x7FFF_FFFF) % 1_000_000
}

/// Der Zeitabschnitt, zu dem der Code passt. Jeder gilt nur einmal, sonst koennte ihn
/// jemand benutzen, der beim Eintippen zugesehen hat.
fn matching(secret: &[u8], input: u32, now: u64, last: u64) -> Option<u64> {
    let step = now / STEP;
    let near = [step, step.saturating_sub(1), step + 1];
    near.into_iter()
        .find(|step| *step > last && code(secret, *step) == input)
}

fn seal(secret: &str) -> Result<String> {
    let sealed = Secret::parse_key(secret).and_then(|s| s.seal());
    sealed.ok_or_else(|| {
        tracing::error!(
            "Der Schlüssel für die Zwei-Faktor-Anmeldung lässt sich nicht verschlüsseln"
        );
        Denied::Failed
    })
}

/// Liest wie eingetippt: Leerzeichen, Striche und Grossbuchstaben stoeren nicht.
fn clean(input: &str) -> String {
    let kept = input.chars().filter(|c| !c.is_whitespace() && *c != '-');
    kept.take(40).collect::<String>().to_lowercase()
}

fn check(tx: &Transaction, account: &str, input: &str, active: bool) -> Result<()> {
    let input = clean(input);
    if active {
        let query = "DELETE FROM spares WHERE account = ?1 AND id = ?2";
        if tx.execute(query, [account, &id(&input)])? > 0 {
            return Ok(());
        }
        // Nur ein Passkey: Dann gibt es ausser den Ersatzcodes keine.
        if !is_active(tx, account)? {
            return Err(Denied::Code);
        }
    }
    let query = "SELECT secret, step FROM second WHERE account = ?1 AND active = ?2";
    let found = tx.query_row(query, (account, active), |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
    });
    let (sealed, last) = found.optional()?.ok_or(Denied::Missing)?;
    if input.len() != 6 || !input.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Denied::Code);
    }
    let secret = Secret::unseal_key(&sealed).and_then(|s| from_base32(s.expose()));
    let Some(secret) = secret else {
        tracing::error!("Ein Schlüssel für die Zwei-Faktor-Anmeldung ist nicht lesbar");
        return Err(Denied::Failed);
    };
    let number = input.parse().map_err(|_| Denied::Code)?;
    let step = matching(&secret, number, now(), last as u64).ok_or(Denied::Code)?;
    let query = "UPDATE second SET step = ?2 WHERE account = ?1";
    tx.execute(query, (account, step as i64))?;
    Ok(())
}

pub(super) fn is_active(db: &Connection, account: &str) -> Result<bool> {
    let query = "SELECT 1 FROM second WHERE account = ?1 AND active = 1";
    Ok(db.prepare_cached(query)?.exists([account])?)
}

/// Codes aus einer App oder mindestens ein Passkey.
pub(super) fn has(db: &Connection, account: &str) -> Result<bool> {
    Ok(is_active(db, account)? || passkey::count(db, account)? > 0)
}

pub(super) fn is_required(db: &Connection) -> Result<bool> {
    let mut query = db.prepare_cached("SELECT second FROM policy")?;
    Ok(query.query_row([], |r| r.get(0))?)
}

/// Prueft den Code, falls das Konto einen verlangt.
pub(super) fn demand(tx: &Transaction, account: &str, code: Option<&str>) -> Result<()> {
    match (has(tx, account)?, code) {
        (false, _) => Ok(()),
        (true, None) => Err(Denied::Second),
        (true, Some(code)) => check(tx, account, code, true),
    }
}

/// Entfernt jeden zweiten Faktor.
pub(super) fn forget(db: &Connection, account: &str) -> Result<bool> {
    db.execute("DELETE FROM spares WHERE account = ?1", [account])?;
    let query = "DELETE FROM passkeys WHERE account = ?1";
    let keys = db.execute(query, [account])?;
    let query = "DELETE FROM second WHERE account = ?1";
    Ok(db.execute(query, [account])? + keys > 0)
}

/// Entfernt alle Passkeys. Die App bleibt, sonst reichte danach ein Link allein.
pub(super) fn forget_keys(db: &Connection, account: &str) -> Result<()> {
    db.execute("DELETE FROM passkeys WHERE account = ?1", [account])?;
    if !has(db, account)? {
        db.execute("DELETE FROM spares WHERE account = ?1", [account])?;
    }
    Ok(())
}

/// Ohne zweiten Faktor haben Ersatzcodes nichts zu ersetzen.
pub(super) fn drop_spares_if_last(tx: &Transaction, account: &str) -> Result<()> {
    if has(tx, account)? {
        return Ok(());
    }
    if is_required(tx)? {
        return invalid("Ein Admin verlangt von allen einen zweiten Faktor.");
    }
    tx.execute("DELETE FROM spares WHERE account = ?1", [account])?;
    Ok(())
}

/// Ersetzt alle bisherigen Ersatzcodes. In der Datenbank stehen nur Pruefsummen.
pub(super) fn new_spares(tx: &Transaction, account: &str) -> Result<Vec<String>> {
    tx.execute("DELETE FROM spares WHERE account = ?1", [account])?;
    let mut all = vec![];
    for _ in 0..SPARES {
        let letters = bytes::<10>()?.map(|b| LETTERS[(b & 31) as usize] as char);
        let raw: String = letters.iter().collect::<String>().to_lowercase();
        tx.execute("INSERT INTO spares VALUES (?1, ?2)", [account, &id(&raw)])?;
        all.push(format!("{}-{}", &raw[..5], &raw[5..]));
    }
    Ok(all)
}

/// Anzeigename in der App. Umlaute brauchen im QR-Code dreimal so viel Platz.
fn label(name: &str) -> String {
    let mut label = String::new();
    for byte in name.bytes() {
        match byte {
            b if b.is_ascii_alphanumeric() => label.push(b as char),
            b => label += &format!("%{b:02X}"),
        }
    }
    match label.len() {
        0..=60 => label,
        _ => "Konto".into(),
    }
}

impl Auth {
    pub async fn second(&self, account: String) -> Result<Second> {
        self.db(move |db| {
            let query = "SELECT count(*) FROM spares WHERE account = ?1";
            Ok(Second {
                active: is_active(db, &account)?,
                spares: db.query_row(query, [&account], |r| r.get(0))?,
                required: is_required(db)?,
            })
        })
        .await
    }

    /// Erster Schritt: ein neuer Schluessel. Er gilt erst, wenn ein Code daraus stimmt.
    pub async fn begin_second(
        &self,
        source: &str,
        account: String,
        password: String,
    ) -> Result<Setup> {
        self.check_password(source, &account, password).await?;
        let secret = base32(&bytes::<20>()?);
        let sealed = seal(&secret)?;
        let name = self
            .change(move |tx| {
                if is_active(tx, &account)? {
                    return invalid("Die Zwei-Faktor-Anmeldung ist schon eingeschaltet.");
                }
                let query = "INSERT OR REPLACE INTO second VALUES (?1, ?2, 0, 0)";
                tx.execute(query, [&account, &sealed])?;
                name_of(tx, &account)
            })
            .await?;
        let uri = format!(
            "otpauth://totp/{ISSUER}:{}?secret={secret}&issuer={ISSUER}",
            label(&name)
        );
        let groups: Vec<_> = secret.as_bytes().chunks(4).collect();
        let groups = groups.iter().map(|g| String::from_utf8_lossy(g));
        Ok(Setup {
            qr: qr::path(&uri).ok_or(Denied::Failed)?,
            secret: groups.collect::<Vec<_>>().join(" "),
            uri,
        })
    }

    /// Zweiter Schritt. Liefert die Ersatzcodes und eine neue Sitzung fuer dieses
    /// Geraet, alle anderen sind abgemeldet.
    pub async fn confirm_second(
        &self,
        account: String,
        code: String,
    ) -> Result<(Vec<String>, String)> {
        self.change(move |tx| {
            check(tx, &account, &code, false)?;
            tx.execute(
                "UPDATE second SET active = 1 WHERE account = ?1",
                [&account],
            )?;
            tx.execute("DELETE FROM sessions WHERE account = ?1", [&account])?;
            // Wer schon einen Passkey hat, hat auch schon Ersatzcodes.
            let spares = match passkey::count(tx, &account)? {
                0 => new_spares(tx, &account)?,
                _ => vec![],
            };
            Ok((spares, add_session(tx, &account)?))
        })
        .await
    }

    pub async fn stop_second(
        &self,
        source: &str,
        account: String,
        password: String,
        code: String,
    ) -> Result<()> {
        self.check_password(source, &account, password).await?;
        self.with_code(source, account, Some(code), |tx, account| {
            tx.execute("DELETE FROM second WHERE account = ?1", [account])?;
            drop_spares_if_last(tx, account)
        })
        .await
    }

    pub async fn renew_spares(
        &self,
        source: &str,
        account: String,
        password: String,
        code: String,
    ) -> Result<Vec<String>> {
        self.check_password(source, &account, password).await?;
        self.with_code(source, account, Some(code), |tx, account| {
            match has(tx, account)? {
                true => new_spares(tx, account),
                false => Err(Denied::Missing),
            }
        })
        .await
    }

    /// Fuer Leute, die Handy und Ersatzcodes verloren haben. Liefert den Namen.
    pub async fn drop_second(&self, account: String) -> Result<String> {
        self.change(move |tx| {
            let name = name_of(tx, &account)?;
            match forget(tx, &account)? {
                true => Ok(name),
                false => Err(Denied::Missing),
            }
        })
        .await
    }

    /// Fuehrt etwas aus, wofuer der Code stimmen muss. Fehlversuche bremsen nicht nur die
    /// Adresse, sondern auch das Konto: Sonst liessen sich die Codes ueber viele
    /// Adressen durchprobieren. Dafuer braucht man schon das Passwort.
    pub(super) async fn with_code<T: Send + 'static>(
        &self,
        source: &str,
        account: String,
        code: Option<String>,
        work: impl FnOnce(&Transaction, &str) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let own = format!("Konto {account}");
        let given = code.is_some();
        if given {
            self.count(source, std::time::Instant::now())?;
            self.count(&own, std::time::Instant::now())?;
        }
        let done = self.change(move |tx| {
            demand(tx, &account, code.as_deref())?;
            work(tx, &account)
        });
        let done = done.await;
        if given && !matches!(done, Err(Denied::Code)) {
            self.forgive(source);
            self.forgive(&own);
        }
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_match_the_standard() {
        // Anhang B von RFC 6238, dort mit acht Stellen.
        let secret = b"12345678901234567890";
        for (time, expected) in [
            (59, 287_082),
            (1_111_111_109, 81_804),
            (1_234_567_890, 5_924),
            (20_000_000_000, 353_130),
        ] {
            assert_eq!(code(secret, time / STEP), expected);
            assert_eq!(matching(secret, expected, time, 0), Some(time / STEP));
            assert_eq!(matching(secret, expected, time + 30, 0), Some(time / STEP));
            assert_eq!(matching(secret, expected, time + 60, 0), None);
            assert_eq!(matching(secret, expected, time, time / STEP), None);
        }
        assert_eq!(
            base32(b"12345678901234567890"),
            "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ"
        );
        let back = from_base32("GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ");
        assert_eq!(back.unwrap(), b"12345678901234567890");
        assert_eq!(label("Jörg K."), "J%C3%B6rg%20K%2E");
        assert_eq!(label(&"ö".repeat(32)), "Konto");
    }
}
