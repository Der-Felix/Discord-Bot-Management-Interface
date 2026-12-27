//! Briefe ueber einen eigenen Mailserver verschicken. Empfangen wird nichts.

use std::{net::IpAddr, sync::Arc, time::Duration};

use futures::{future::BoxFuture, FutureExt};
use lettre::{
    message::{header::ContentType, Mailbox},
    transport::smtp::{
        authentication::Credentials,
        client::{Tls, TlsParameters, TlsVersion},
        Error,
    },
    Address, AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor,
};
use serde::{Deserialize, Serialize};

use crate::secret::Secret;

const TIMEOUT: Duration = Duration::from_secs(15);
const FROM: &str = "Discord Bot Management Interface";

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Security {
    /// Von Anfang an verschluesselt, meist Port 465.
    Tls,
    /// Wird nach der Begruessung verschluesselt, meist Port 587. Ohne geht nichts hinaus.
    Starttls,
    /// Nur fuer einen Mailserver auf demselben Geraet.
    None,
}

#[derive(Clone)]
pub struct Server {
    pub host: String,
    pub port: u16,
    pub security: Security,
    pub user: String,
    pub password: Option<Secret>,
    pub sender: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Letter {
    pub to: String,
    pub subject: String,
    pub text: String,
}

/// Warum ein Brief nicht hinausging.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Refused {
    Login,
    Tls,
    /// Der Server lehnt Absender, Empfaenger oder Inhalt ab.
    Rejected,
    /// Voruebergehend, der naechste Versuch lohnt sich.
    Later,
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Login => "Der Mailserver lehnt Benutzername oder Passwort ab.",
            Self::Tls => {
                "Die verschlüsselte Verbindung kam nicht zustande. Prüfe Port, \
                 Verschlüsselung und das Zertifikat des Mailservers."
            }
            Self::Rejected => {
                "Der Mailserver nimmt die Nachricht nicht an. Prüfe Absender und Empfänger."
            }
            Self::Later => "Der Mailserver ist nicht erreichbar. Prüfe Adresse und Port.",
        })
    }
}

pub type Send = Arc<
    dyn Fn(Server, Letter) -> BoxFuture<'static, Result<(), Refused>> + std::marker::Send + Sync,
>;

/// Der echte Weg zum Mailserver.
pub fn smtp() -> Send {
    Arc::new(|server, letter| post(server, letter).boxed())
}

/// Ob ein Name dieses Geraet selbst meint. Nur dorthin geht Post unverschluesselt.
pub fn is_here(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

pub fn address(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let address: Address = raw.parse().ok()?;
    let ok = raw.len() <= 254 && raw.is_ascii() && address.domain().contains('.');
    ok.then(|| address.to_string().to_lowercase())
}

async fn post(server: Server, letter: Letter) -> Result<(), Refused> {
    let bad = |_| Refused::Rejected;
    let from: Address = server.sender.parse().map_err(|_| Refused::Rejected)?;
    let to: Address = letter.to.parse().map_err(|_| Refused::Rejected)?;
    let message = Message::builder()
        .from(Mailbox::new(Some(FROM.into()), from))
        .to(Mailbox::new(None, to))
        .subject(letter.subject)
        .header(ContentType::TEXT_PLAIN)
        .body(letter.text)
        .map_err(bad)?;
    let tls = || {
        TlsParameters::builder(server.host.clone())
            .set_min_tls_version(TlsVersion::Tlsv12)
            .build_rustls()
            .map_err(|_| Refused::Tls)
    };
    let tls = match server.security {
        Security::Tls => Tls::Wrapper(tls()?),
        Security::Starttls => Tls::Required(tls()?),
        Security::None if is_here(&server.host) => Tls::None,
        Security::None => return Err(Refused::Tls),
    };
    let mut way = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&server.host)
        .port(server.port)
        .timeout(Some(TIMEOUT))
        .tls(tls);
    if let Some(password) = &server.password {
        let password = password.expose().to_owned();
        way = way.credentials(Credentials::new(server.user.clone(), password));
    }
    let sent = tokio::time::timeout(2 * TIMEOUT, way.build().send(message)).await;
    match sent {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(e)) => Err(reason(&e)),
        Err(_) => Err(Refused::Later),
    }
}

/// Die Antwort des Servers steht nur im Protokoll, sie kann Internes verraten.
fn reason(e: &Error) -> Refused {
    tracing::warn!("Der Mailserver hat eine Nachricht nicht angenommen: {e}");
    let code = e.status().map(|code| code.to_string());
    match code.as_deref() {
        Some("530" | "534" | "535" | "538") => Refused::Login,
        _ if e.is_permanent() => Refused::Rejected,
        _ if e.is_tls() || e.is_client() || handshake(e) => Refused::Tls,
        _ => Refused::Later,
    }
}

/// Ein abgelehntes Zertifikat meldet die Verbindung als ungueltige Daten.
fn handshake(e: &Error) -> bool {
    let mut next = std::error::Error::source(e);
    while let Some(cause) = next {
        let io = cause.downcast_ref::<std::io::Error>();
        if io.is_some_and(|io| io.kind() == std::io::ErrorKind::InvalidData) {
            return true;
        }
        next = cause.source();
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_cannot_carry_headers() {
        assert_eq!(
            address(" Anna@Example.org ").as_deref(),
            Some("anna@example.org")
        );
        for bad in [
            "",
            "anna",
            "anna@localhost",
            "anna@example.org\r\nBcc: x@example.org",
            "a@example.org, b@example.org",
            "Anna <anna@example.org>",
        ] {
            assert_eq!(address(bad), None, "{bad}");
        }
    }

    #[tokio::test]
    async fn plain_text_never_leaves_this_device() {
        let server = Server {
            host: "mail.example.org".into(),
            port: 25,
            security: Security::None,
            user: String::new(),
            password: None,
            sender: "bmi@example.org".into(),
        };
        let letter = Letter {
            to: "anna@example.org".into(),
            subject: "x".into(),
            text: "x".into(),
        };
        assert_eq!(smtp()(server, letter).await, Err(Refused::Tls));
    }
}
