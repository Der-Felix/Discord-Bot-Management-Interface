//! Verschluesselung fuer Linux und macOS mit einem Schluessel in eigener Datei.
//!
//! Der Schluessel liegt getrennt vom gespeicherten Stand und ist nur fuer das eigene
//! Konto lesbar. Eine kopierte `discord-bmi.json` verraet damit kein Token. Wer beide
//! Dateien lesen darf, kann sie entschluesseln, wie unter Windows dasselbe Konto.

use std::{
    fs::{self, OpenOptions},
    io::{self, Error, ErrorKind, Write},
    path::Path,
};

use chacha20poly1305::{
    aead::{Aead, AeadCore, KeyInit, OsRng},
    Key, XChaCha20Poly1305, XNonce,
};

const NONCE: usize = 24;

/// Liest den Schluessel und legt ihn beim ersten Mal an. Eine beschaedigte Datei
/// bleibt, sonst waeren alle Tokens darunter endgueltig verloren.
pub fn load(file: &Path) -> io::Result<Key> {
    match fs::read(file) {
        Ok(bytes) if bytes.len() == 32 => {
            private(file)?;
            Ok(*Key::from_slice(&bytes))
        }
        Ok(_) => Err(Error::new(ErrorKind::InvalidData, "falsche Länge")),
        Err(e) if e.kind() == ErrorKind::NotFound => create(file),
        Err(e) => Err(e),
    }
}

fn create(file: &Path) -> io::Result<Key> {
    let key = XChaCha20Poly1305::generate_key(&mut OsRng);
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut out = options.open(file)?;
    out.write_all(&key)?;
    out.sync_all()?;
    Ok(key)
}

/// Nimmt anderen Konten den Zugriff. Von aussen eingebundene Dateien gehoeren oft
/// einem anderen Konto, dann regelt es der Betreiber.
fn private(file: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(file)?.permissions().mode();
        if mode & 0o077 != 0
            && fs::set_permissions(file, fs::Permissions::from_mode(0o600)).is_err()
        {
            tracing::warn!("Andere Konten können die Schlüsseldatei {file:?} lesen");
        }
    }
    let _ = file;
    Ok(())
}

pub fn seal(key: &Key, data: &[u8]) -> Option<Vec<u8>> {
    let nonce = XChaCha20Poly1305::generate_nonce(&mut OsRng);
    let sealed = XChaCha20Poly1305::new(key).encrypt(&nonce, data).ok()?;
    Some([nonce.as_slice(), &sealed].concat())
}

pub fn open(key: &Key, data: &[u8]) -> Option<Vec<u8>> {
    let (nonce, sealed) = data.split_at_checked(NONCE)?;
    XChaCha20Poly1305::new(key)
        .decrypt(XNonce::from_slice(nonce), sealed)
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_is_created_once_and_opens_only_its_own_data() {
        let dir = std::env::temp_dir().join(format!("discord-bmi-key-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        let file = dir.join("discord-bmi.key");
        let key = load(&file).unwrap();
        assert_eq!(load(&file).unwrap(), key);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = || fs::metadata(&file).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(), 0o600);
            fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
            load(&file).unwrap();
            assert_eq!(mode(), 0o600);
        }

        let sealed = seal(&key, b"geheim").unwrap();
        assert!(!sealed.windows(6).any(|w| w == b"geheim"));
        assert_ne!(seal(&key, b"geheim").unwrap(), sealed);
        assert_eq!(open(&key, &sealed).unwrap(), b"geheim");
        let other = load(&dir.join("anderer.key")).unwrap();
        assert!(open(&other, &sealed).is_none());
        let mut changed = sealed.clone();
        *changed.last_mut().unwrap() ^= 1;
        assert!(open(&key, &changed).is_none());
        assert!(open(&key, &sealed[..10]).is_none());

        fs::write(&file, b"kaputt").unwrap();
        assert!(load(&file).is_err());
        assert_eq!(fs::read(&file).unwrap(), b"kaputt");
        fs::remove_dir_all(&dir).unwrap();
    }
}
