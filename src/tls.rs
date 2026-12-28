//! Zertifikat und Schluessel fuer den eigenen Zugang ueber HTTPS.

use std::sync::{Arc, RwLock};

use base64::{engine::general_purpose::STANDARD, Engine};
use rustls::{
    client::verify_server_name,
    crypto::{ring, CryptoProvider},
    pki_types::{pem::PemObject, CertificateDer, PrivateKeyDer, ServerName},
    server::{ClientHello, ParsedCertificate, ResolvesServerCert},
    sign::CertifiedKey,
    version::{TLS12, TLS13},
    ServerConfig,
};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::{discord::kit::days, secret::Secret};

/// So gross darf eine Datei mit Zertifikaten oder Schluessel sein.
pub const MAX: usize = 64 * 1024;
/// Ab dann erinnert das Programm ans Erneuern.
pub const SOON: i64 = 14 * 86_400;

/// Nur AES-GCM mit Forward Secrecy und die Kurven des NIST, wie es die TR-02102-2 des BSI
/// empfiehlt. Alle Browser der letzten Jahre koennen das.
#[allow(deprecated)] // die Kurven stehen hier selbst
fn provider() -> Arc<CryptoProvider> {
    use ring::{cipher_suite::*, kx_group};
    Arc::new(CryptoProvider {
        cipher_suites: vec![
            TLS13_AES_256_GCM_SHA384,
            TLS13_AES_128_GCM_SHA256,
            TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384,
            TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384,
            TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256,
            TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256,
        ],
        kx_groups: vec![kx_group::SECP256R1, kx_group::SECP384R1],
        ..ring::default_provider()
    })
}

/// Was die Verwaltung ueber ein Zertifikat zeigt. Nichts davon ist geheim.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Info {
    /// Gueltig bis, in Sekunden seit 1970.
    pub until: i64,
    /// Selbst ausgestellt: Browser warnen davor.
    pub own: bool,
    /// Vermutlich fehlt das Zertifikat dazwischen.
    pub lonely: bool,
    /// Zum Vergleichen mit dem, was der Browser anzeigt.
    pub print: String,
}

pub struct Certificate {
    pub key: Arc<CertifiedKey>,
    pub info: Info,
}

impl Certificate {
    /// Liest PEM und prueft alles, woran eine Verbindung spaeter scheitern wuerde. `names` sind
    /// die Adressen, fuer die es gelten muss.
    pub fn read(chain: &str, key: &str, names: &[&str], now: i64) -> Result<Self, String> {
        if chain.len() > MAX || key.len() > MAX {
            return Err("Die Dateien sind zu groß für ein Zertifikat.".into());
        }
        let certs = CertificateDer::pem_slice_iter(chain.as_bytes()).collect::<Result<Vec<_>, _>>();
        let certs = certs.unwrap_or_default();
        if certs.is_empty() {
            let text = "In der ersten Datei steht kein Zertifikat. Sie beginnt mit „-----BEGIN CERTIFICATE-----“.";
            return Err(text.into());
        }
        if key.contains("ENCRYPTED") {
            let text = "Der Schlüssel ist mit einem Passwort geschützt. Entferne es zuerst, zum Beispiel mit „openssl pkey -in alt.pem -out neu.pem“.";
            return Err(text.into());
        }
        let key = PrivateKeyDer::from_pem_slice(key.as_bytes()).map_err(|_| {
            "In der zweiten Datei steht kein Schlüssel. Sie beginnt mit „-----BEGIN PRIVATE KEY-----“ oder ähnlich."
        })?;
        Self::check(certs, key, names, now)
    }

    fn check(
        mut certs: Vec<CertificateDer<'static>>,
        key: PrivateKeyDer<'static>,
        names: &[&str],
        now: i64,
    ) -> Result<Self, String> {
        let signer = ring::sign::any_supported_type(&key)
            .map_err(|_| "Mit diesem Schlüssel geht es nicht. Nimm RSA ab 2048 Bit oder ECDSA.")?;
        // Manche liefern die Kette verkehrt herum. Vorne steht das Zertifikat zum Schluessel.
        let fits = |cert: &CertificateDer<'static>| {
            CertifiedKey::new(vec![cert.clone()], signer.clone())
                .keys_match()
                .is_ok()
        };
        let first = certs
            .iter()
            .position(fits)
            .ok_or("Zertifikat und Schlüssel gehören nicht zusammen.")?;
        certs[..=first].rotate_right(1);

        let facts = Facts::read(&certs[0]).ok_or("Das Zertifikat ist nicht lesbar.")?;
        if facts.until <= now {
            return Err("Das Zertifikat ist abgelaufen.".into());
        }
        if facts.since > now {
            return Err("Das Zertifikat gilt noch nicht. Prüfe die Uhr des Servers.".into());
        }
        let parsed = ParsedCertificate::try_from(&certs[0]);
        let parsed = parsed.map_err(|_| "Das Zertifikat ist nicht lesbar.")?;
        for name in names {
            let server = ServerName::try_from(*name);
            let covered = server.is_ok_and(|server| verify_server_name(&parsed, &server).is_ok());
            if !covered {
                return Err(format!("Das Zertifikat gilt nicht für {name}."));
            }
        }
        let print: Vec<_> = Sha256::digest(&certs[0])
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect();
        let info = Info {
            until: facts.until,
            own: facts.own,
            lonely: certs.len() == 1 && !facts.own,
            print: print.join(":"),
        };
        let key = Arc::new(CertifiedKey::new(certs, signer));
        Ok(Self { key, info })
    }

    /// Zum Speichern, ohne alles, was sonst noch in den Dateien stand. Der Schluessel ist
    /// verschluesselt, `None`, wenn das nicht geht.
    pub fn pack(chain: &str, key: &str) -> Option<(Vec<String>, String)> {
        let certs = CertificateDer::pem_slice_iter(chain.as_bytes());
        let certs = certs.map(|cert| Some(STANDARD.encode(cert.ok()?)));
        let key = PrivateKeyDer::from_pem_slice(key.as_bytes()).ok()?;
        let kind = match &key {
            PrivateKeyDer::Pkcs8(_) => "8",
            PrivateKeyDer::Pkcs1(_) => "1",
            PrivateKeyDer::Sec1(_) => "s",
            _ => return None,
        };
        let key = format!("{kind}{}", STANDARD.encode(key.secret_der()));
        Some((
            certs.collect::<Option<_>>()?,
            Secret::parse_long(&key)?.seal()?,
        ))
    }

    pub fn unpack(certs: &[String], key: &str, names: &[&str], now: i64) -> Result<Self, String> {
        let lost = "Der gespeicherte Schlüssel ist nicht lesbar. Lade ihn noch einmal hoch.";
        let certs = certs
            .iter()
            .map(|cert| STANDARD.decode(cert).ok().map(CertificateDer::from));
        let certs = certs.collect::<Option<Vec<_>>>().ok_or(lost)?;
        let key = Secret::unseal_long(key).ok_or(lost)?;
        let (kind, key) = key.expose().split_at_checked(1).ok_or(lost)?;
        let key = STANDARD.decode(key).map_err(|_| lost)?;
        let key = match kind {
            "8" => PrivateKeyDer::Pkcs8(key.into()),
            "1" => PrivateKeyDer::Pkcs1(key.into()),
            "s" => PrivateKeyDer::Sec1(key.into()),
            _ => return Err(lost.into()),
        };
        Self::check(certs, key, names, now)
    }
}

/// Das Zertifikat, das gerade gilt. Ein neues gilt ab der naechsten Verbindung, ohne Neustart.
#[derive(Debug, Default)]
pub struct Shelf(RwLock<Option<Held>>);

#[derive(Debug)]
struct Held {
    key: Arc<CertifiedKey>,
    names: Vec<String>,
}

impl Shelf {
    pub fn put(&self, new: Option<(&Certificate, &[&str])>) {
        let held = new.map(|(certificate, names)| Held {
            key: certificate.key.clone(),
            names: names.iter().map(|name| (*name).to_owned()).collect(),
        });
        *self.0.write().unwrap_or_else(|e| e.into_inner()) = held;
    }
}

impl ResolvesServerCert for Shelf {
    /// Wer nur die IP-Adresse kennt, erfaehrt hier nicht, welche Domain dazugehoert.
    fn resolve(&self, hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        let name = hello.server_name()?;
        let held = self.0.read().unwrap_or_else(|e| e.into_inner());
        let held = held.as_ref()?;
        let known = held.names.iter().any(|own| own.eq_ignore_ascii_case(name));
        known.then(|| held.key.clone())
    }
}

/// `strict`: nur TLS 1.3, sonst auch TLS 1.2 fuer aeltere Geraete.
pub fn config(shelf: Arc<Shelf>, strict: bool) -> Result<Arc<ServerConfig>, rustls::Error> {
    let versions: &[_] = match strict {
        true => &[&TLS13],
        false => &[&TLS13, &TLS12],
    };
    let mut config = ServerConfig::builder_with_provider(provider())
        .with_protocol_versions(versions)?
        .with_no_client_auth()
        .with_cert_resolver(shelf);
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(Arc::new(config))
}

struct Facts {
    since: i64,
    until: i64,
    own: bool,
}

impl Facts {
    /// Geht durch den Anfang eines X.509-Zertifikats bis zur Gueltigkeit und zum Inhaber.
    fn read(der: &[u8]) -> Option<Self> {
        let (whole, _) = part(der, 0x30)?;
        let (mut rest, _) = part(whole, 0x30)?;
        // Die Version fehlt nur bei sehr alten.
        if let Some((_, after)) = part(rest, 0xa0) {
            rest = after;
        }
        let (_, rest) = part(rest, 0x02)?;
        let (_, rest) = part(rest, 0x30)?;
        let (issuer, rest) = part(rest, 0x30)?;
        let (valid, rest) = part(rest, 0x30)?;
        let (subject, _) = part(rest, 0x30)?;
        let (since, valid) = time(valid)?;
        let (until, _) = time(valid)?;
        Some(Self {
            since,
            until,
            own: issuer == subject,
        })
    }
}

/// Inhalt des ersten Teils, wenn er diese Kennung hat, und alles danach.
fn part(data: &[u8], tag: u8) -> Option<(&[u8], &[u8])> {
    let (&found, rest) = data.split_first()?;
    let (&length, rest) = rest.split_first()?;
    if found != tag {
        return None;
    }
    let (length, rest) = match length {
        0..=0x7f => (usize::from(length), rest),
        0x81..=0x83 => {
            let (digits, rest) = rest.split_at_checked(usize::from(length & 0x7f))?;
            let add = |sum, digit: &u8| sum << 8 | usize::from(*digit);
            (digits.iter().fold(0, add), rest)
        }
        _ => return None,
    };
    rest.split_at_checked(length)
}

/// `YYMMDDHHMMSSZ` oder mit vierstelligem Jahr.
fn time(data: &[u8]) -> Option<(i64, &[u8])> {
    let (short, (text, rest)) = match part(data, 0x17) {
        Some(found) => (true, found),
        None => (false, part(data, 0x18)?),
    };
    let text = std::str::from_utf8(text).ok()?.strip_suffix('Z')?;
    if !text.bytes().all(|b| b.is_ascii_digit()) || text.len() != if short { 12 } else { 14 } {
        return None;
    }
    let (year, text) = text.split_at(if short { 2 } else { 4 });
    let year: i64 = year.parse().ok()?;
    let year = match short {
        true if year >= 50 => 1900 + year,
        true => 2000 + year,
        false => year,
    };
    let number = |at: usize| text[at * 2..at * 2 + 2].parse::<u32>().ok();
    let day = days(number(1)?, number(0)?, year)?;
    let seconds = number(2)? * 3600 + number(3)? * 60 + number(4)?;
    Some((day * 86_400 + i64::from(seconds), rest))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rcgen::{
        date_time_ymd, BasicConstraints, CertificateParams, CertifiedIssuer, IsCa, KeyPair,
    };

    const NOW: i64 = 1_800_000_000;

    fn pem(kind: &str, der: &[u8]) -> String {
        let text = STANDARD.encode(der);
        format!("-----BEGIN {kind}-----\n{text}\n-----END {kind}-----\n")
    }

    fn pem_cert(der: &[u8]) -> String {
        pem("CERTIFICATE", der)
    }

    fn pem_key(key: &KeyPair) -> String {
        pem("PRIVATE KEY", &key.serialize_der())
    }

    fn issuer() -> CertifiedIssuer<'static, KeyPair> {
        let mut params = CertificateParams::new(Vec::new()).unwrap();
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        CertifiedIssuer::self_signed(params, KeyPair::generate().unwrap()).unwrap()
    }

    fn make(issuer: &CertifiedIssuer<'static, KeyPair>, until: i32) -> (String, String) {
        let key = KeyPair::generate().unwrap();
        let names = vec!["bots.example.org".to_owned(), "*.example.net".to_owned()];
        let mut params = CertificateParams::new(names).unwrap();
        params.not_before = date_time_ymd(2020, 1, 1);
        params.not_after = date_time_ymd(until, 3, 1);
        params
            .distinguished_name
            .push(rcgen::DnType::CommonName, "Bots");
        let cert = params.signed_by(&key, issuer).unwrap();
        (pem_cert(cert.der()), pem_key(&key))
    }

    #[test]
    fn certificates_are_checked_before_they_are_used() {
        let ca = issuer();
        let (cert, key) = make(&ca, 2028);
        let read = |chain: &str, key: &str, names: &[&str]| {
            Certificate::read(chain, key, names, NOW).map(|found| found.info)
        };
        let info = read(&cert, &key, &["bots.example.org"]).unwrap();
        // 1. Maerz 2028.
        assert_eq!(
            (info.until, info.own, info.lonely),
            (1_835_481_600, false, true)
        );
        assert_eq!(info.print.len(), 95);
        assert!(read(&cert, &key, &["bots.example.org", "status.example.net"]).is_ok());

        let root = pem_cert(ca.der());
        let both = format!("{cert}\n{root}");
        let swapped = format!("{root}\n{cert}");
        for chain in [&both, &swapped] {
            let found = Certificate::read(chain, &key, &["bots.example.org"], NOW).unwrap();
            assert!(!found.info.lonely && found.info.print == info.print);
            assert_eq!(found.key.cert.len(), 2);
        }

        let (_, other) = make(&ca, 2028);
        let (old, old_key) = make(&ca, 2024);
        for (chain, key, name, expected) in [
            (
                cert.as_str(),
                other.as_str(),
                "bots.example.org",
                "gehören nicht",
            ),
            (&old, &old_key, "bots.example.org", "abgelaufen"),
            (&cert, &key, "andere.example.org", "gilt nicht für andere"),
            (&cert, &key, "example.net", "gilt nicht für example.net"),
            ("Unsinn", &key, "bots.example.org", "kein Zertifikat"),
            (&cert, "Unsinn", "bots.example.org", "kein Schlüssel"),
            (&cert, &cert, "bots.example.org", "kein Schlüssel"),
            (
                &cert,
                "-----BEGIN ENCRYPTED PRIVATE KEY-----",
                "x",
                "Passwort",
            ),
        ] {
            let text = read(chain, key, &[name]).unwrap_err();
            assert!(text.contains(expected), "{expected}: {text}");
            assert!(!text.contains(key));
        }
        let early = Certificate::read(&cert, &key, &[], 0).err().unwrap();
        assert!(early.contains("noch nicht"));
        let own = CertificateParams::new(vec!["a.example.org".into()]).unwrap();
        let own_key = KeyPair::generate().unwrap();
        let own = pem_cert(own.self_signed(&own_key).unwrap().der());
        assert!(read(&own, &pem_key(&own_key), &[]).unwrap().own);
    }

    #[test]
    fn stored_keys_are_sealed_and_come_back() {
        let ca = issuer();
        let (cert, key) = make(&ca, 2028);
        // Ein Schluessel, der versehentlich mit in der ersten Datei steht, geht nicht mit.
        let (certs, sealed) = Certificate::pack(&format!("{key}{cert}"), &key).unwrap();
        assert_eq!(certs.len(), 1);
        let secret: String = key.lines().filter(|l| !l.starts_with('-')).collect();
        assert!(!sealed.contains(&secret[..20]) && !certs[0].contains(&secret[..20]));
        let back = Certificate::unpack(&certs, &sealed, &["bots.example.org"], NOW).unwrap();
        assert!(back.key.keys_match().is_ok());
        assert!(Certificate::unpack(&certs, "00", &[], NOW).is_err());
    }

    #[test]
    fn broken_certificates_do_no_harm() {
        let ca = issuer();
        let good = ca.der().to_vec();
        for at in 0..good.len().min(400) {
            let mut bad = good.clone();
            bad[at] ^= 0xff;
            let _ = Facts::read(&bad);
            let _ = Facts::read(&good[..at]);
        }
        for text in [
            &b"\x17\x0d991332000000Z"[..],
            b"\x17\x02ZZ",
            b"\x18\x00",
            b"\x17\x84\xff\xff\xff\xff",
        ] {
            assert!(time(text).is_none());
        }
    }
}
