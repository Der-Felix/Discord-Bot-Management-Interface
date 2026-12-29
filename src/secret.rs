#[cfg(any(not(windows), test))]
mod keyfile;

use std::{
    fmt,
    sync::{Arc, OnceLock},
};

/// Haelt ein Bot-Token oder einen API-Schluessel. Bewusst ohne `Serialize`/`Display`; `Debug` ist geschwaerzt.
#[derive(Clone)]
pub struct Secret {
    raw: String,
    /// Nur einmal verschluesseln: Das Ergebnis ist jedes Mal anders.
    sealed: Arc<OnceLock<Option<String>>>,
}

impl PartialEq for Secret {
    fn eq(&self, other: &Self) -> bool {
        self.raw == other.raw
    }
}

impl Secret {
    /// Prueft nur die Form. Ob das Token gueltig ist, entscheidet Discord beim Start.
    pub fn parse(raw: &str) -> Option<Self> {
        let t = raw.trim();
        let t = t.strip_prefix("Bot ").unwrap_or(t).trim();
        let charset_ok = t
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'));
        let parts: Vec<&str> = t.split('.').collect();
        let ok = (50..=200).contains(&t.len())
            && charset_ok
            && parts.len() == 3
            && parts.iter().all(|p| !p.is_empty());
        ok.then(|| Self {
            raw: t.to_owned(),
            sealed: Arc::default(),
        })
    }

    /// API-Schluessel fuer den KI-Chat, auch hier nur die Form.
    pub fn parse_key(raw: &str) -> Option<Self> {
        let raw = raw.trim();
        let ok = (20..=300).contains(&raw.len()) && raw.bytes().all(|b| b.is_ascii_graphic());
        ok.then(|| Self {
            raw: raw.to_owned(),
            sealed: Arc::default(),
        })
    }

    /// Passwort fuer den Mailserver. Dessen Regeln kennt nur der Anbieter.
    pub fn parse_password(raw: &str) -> Option<Self> {
        let ok = (1..=300).contains(&raw.len()) && !raw.chars().any(char::is_control);
        ok.then(|| Self {
            raw: raw.to_owned(),
            sealed: Arc::default(),
        })
    }

    /// Schluessel eines Zertifikats oder Cookies in einer Zeile. Beides ist schon geprueft.
    pub fn parse_long(raw: &str) -> Option<Self> {
        let ok = raw.len() <= 1_000_000 && raw.bytes().all(|b| b.is_ascii_graphic());
        ok.then(|| Self {
            raw: raw.to_owned(),
            sealed: Arc::default(),
        })
    }

    pub fn unseal_long(sealed: &str) -> Option<Self> {
        Self::parse_long(&Self::open(sealed)?)
    }

    pub fn unseal_password(sealed: &str) -> Option<Self> {
        Self::parse_password(&Self::open(sealed)?)
    }

    /// Fassung zum Speichern. Lesbar nur mit demselben Windows-Konto, sonst mit der
    /// Schluesseldatei. `None`, wenn das nicht geht; dann wird das Token nicht gespeichert.
    pub fn seal(&self) -> Option<String> {
        let seal = || {
            let sealed = protect(self.raw.as_bytes(), true)?;
            Some(sealed.iter().map(|b| format!("{b:02x}")).collect())
        };
        self.sealed.get_or_init(seal).clone()
    }

    pub fn unseal(sealed: &str) -> Option<Self> {
        Self::parse(&Self::open(sealed)?)
    }

    pub fn unseal_key(sealed: &str) -> Option<Self> {
        Self::parse_key(&Self::open(sealed)?)
    }

    fn open(sealed: &str) -> Option<String> {
        let digits = sealed.as_bytes().chunks(2);
        let bytes: Option<Vec<u8>> = digits
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
            .collect();
        String::from_utf8(protect(&bytes?, false)?).ok()
    }

    /// Der erste Abschnitt eines Tokens ist die Nutzer-ID des Bots. Ein in Discord
    /// zurueckgesetztes Token gehoert also zur selben Identitaet.
    pub fn same_identity(&self, other: &Self) -> bool {
        self.raw.split('.').next() == other.raw.split('.').next()
    }

    pub fn expose(&self) -> &str {
        &self.raw
    }
}

/// Ver- oder entschluesselt mit dem angemeldeten Windows-Konto (DPAPI).
#[cfg(windows)]
fn protect(data: &[u8], seal: bool) -> Option<Vec<u8>> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
        },
    };
    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len().try_into().ok()?,
        pbData: data.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    let flags = CRYPTPROTECT_UI_FORBIDDEN;
    // SAFETY: `input` zeigt auf `data`, das den Aufruf ueberlebt und nur gelesen wird.
    // Bei Erfolg gehoert der Puffer in `output` uns, bis `LocalFree` ihn freigibt.
    unsafe {
        let ok = if seal {
            CryptProtectData(&input, null(), null(), null(), null(), flags, &mut output)
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                flags,
                &mut output,
            )
        };
        if ok == 0 || output.pbData.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Some(bytes)
    }
}

/// Ver- oder entschluesselt mit der Schluesseldatei neben dem gespeicherten Stand.
#[cfg(not(windows))]
fn protect(data: &[u8], seal: bool) -> Option<Vec<u8>> {
    static KEY: OnceLock<Option<chacha20poly1305::Key>> = OnceLock::new();
    let key = KEY.get_or_init(|| {
        let file = crate::state::key_path();
        let key = keyfile::load(&file);
        if let Err(e) = &key {
            tracing::error!(
                "Schlüsseldatei {file:?} nicht nutzbar, Tokens werden nicht gespeichert: {e}"
            );
        }
        key.ok()
    });
    match seal {
        true => keyfile::seal(key.as_ref()?, data),
        false => keyfile::open(key.as_ref()?, data),
    }
}

/// Legt die Schluesseldatei an, falls es sie noch nicht gibt. Danach koennen mehrere
/// Prozesse sie nutzen, ohne dass zwei gleichzeitig eine anlegen.
pub fn prepare() {
    let _ = protect(b"-", true);
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(***)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sealed_tokens_are_unreadable_and_come_back() {
        let raw = format!("{0}.GEHEIM.{0}", "a".repeat(24));
        let secret = Secret::parse(&raw).unwrap();
        let sealed = secret.seal().unwrap();
        assert!(!sealed.contains(&raw) && sealed.len() > raw.len());
        assert_eq!(secret.seal().unwrap(), sealed);
        assert_eq!(Secret::unseal(&sealed).unwrap().expose(), raw);
        for bad in ["", "zz", "ä", &sealed[2..]] {
            assert!(Secret::unseal(bad).is_none());
        }
    }
}
