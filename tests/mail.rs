//! Der echte Weg zum Mailserver, gegen einen nachgemachten mit eigener Zertifizierungsstelle.
//! Eigenes Programm, weil `SSL_CERT_FILE` fuer den ganzen Prozess gilt.

use std::sync::{Arc, Mutex};

use base64::{engine::general_purpose::STANDARD, Engine};
use bot_manager::{
    mail::{smtp, Letter, Refused, Security, Server},
    secret::Secret,
};
use rcgen::{BasicConstraints, CertificateParams, CertifiedIssuer, IsCa, KeyPair};
use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader},
    net::TcpListener,
};
use tokio_rustls::TlsAcceptor;

/// Alles, was beim Server ankam: Befehle und Briefe.
type Seen = Arc<Mutex<Vec<String>>>;

#[derive(Clone, Copy, PartialEq)]
enum Style {
    Tls,
    Starttls,
    /// Verschweigt STARTTLS, wie ein Angreifer auf der Leitung.
    Stripped,
}

struct Issuer(CertifiedIssuer<'static, KeyPair>);

impl Issuer {
    fn new() -> Self {
        let mut params = CertificateParams::new(Vec::new()).unwrap();
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        let key = KeyPair::generate().unwrap();
        Self(CertifiedIssuer::self_signed(params, key).unwrap())
    }

    fn acceptor(&self, name: &str) -> TlsAcceptor {
        let key = KeyPair::generate().unwrap();
        let params = CertificateParams::new(vec![name.to_owned()]).unwrap();
        let cert = params.signed_by(&key, &self.0).unwrap();
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der()));
        #[allow(deprecated)] // nur ein Testserver
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![cert.der().clone()], key)
            .unwrap();
        TlsAcceptor::from(Arc::new(config))
    }
}

/// Spricht SMTP, bis der Client geht oder die Verbindung verschluesseln will.
async fn talk<S: AsyncRead + AsyncWrite + Unpin>(
    stream: S,
    offers: &str,
    greet: bool,
    seen: &Seen,
) -> Option<S> {
    let mut stream = BufReader::new(stream);
    if greet {
        stream.write_all(b"220 test\r\n").await.ok()?;
    }
    let mut data = false;
    loop {
        let mut line = String::new();
        if stream.read_line(&mut line).await.ok()? == 0 {
            return None;
        }
        let line = line.trim_end();
        seen.lock().unwrap().push(line.to_owned());
        let answer = match line.split(' ').next().unwrap_or_default() {
            "." => {
                data = false;
                "250 ok".to_owned()
            }
            _ if data => continue,
            "EHLO" => format!("250-test\r\n250 {offers}"),
            "STARTTLS" => {
                stream.write_all(b"220 los\r\n").await.ok()?;
                return Some(stream.into_inner());
            }
            "AUTH" => "235 ok".to_owned(),
            "DATA" => {
                data = true;
                "354 los".to_owned()
            }
            _ => "250 ok".to_owned(),
        };
        let answer = format!("{answer}\r\n");
        stream.write_all(answer.as_bytes()).await.ok()?;
        stream.flush().await.ok()?;
    }
}

async fn serve(style: Style, tls: TlsAcceptor) -> (u16, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Seen::default();
    let log = seen.clone();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let (tls, log) = (tls.clone(), log.clone());
            tokio::spawn(async move {
                let raw = match style {
                    Style::Tls => Some(stream),
                    Style::Starttls => talk(stream, "STARTTLS", true, &log).await,
                    Style::Stripped => talk(stream, "AUTH PLAIN", true, &log).await,
                };
                let Some(raw) = raw else { return };
                if let Ok(stream) = tls.accept(raw).await {
                    talk(stream, "AUTH PLAIN", style == Style::Tls, &log).await;
                }
            });
        }
    });
    (port, seen)
}

async fn send(port: u16, security: Security) -> Result<(), Refused> {
    let server = Server {
        host: "localhost".into(),
        port,
        security,
        user: "bmi".into(),
        password: Secret::parse_password("Postkennwort"),
        sender: "bmi@example.org".into(),
    };
    let letter = Letter {
        to: "anna@example.org".into(),
        subject: "Prüfung".into(),
        text: "geheimer Link".into(),
    };
    smtp()(server, letter).await
}

#[tokio::test]
async fn letters_only_travel_over_trusted_connections() {
    let trusted = Issuer::new();
    let file = std::env::temp_dir().join(format!("bmi-ca-{}.pem", std::process::id()));
    let cert = STANDARD.encode(trusted.0.der());
    let pem = format!("-----BEGIN CERTIFICATE-----\n{cert}\n-----END CERTIFICATE-----\n");
    std::fs::write(&file, pem).unwrap();
    std::env::set_var("SSL_CERT_FILE", &file);

    for (style, security) in [
        (Style::Tls, Security::Tls),
        (Style::Starttls, Security::Starttls),
    ] {
        let (port, seen) = serve(style, trusted.acceptor("localhost")).await;
        assert_eq!(send(port, security).await, Ok(()));
        let seen = seen.lock().unwrap().join("\n");
        assert!(seen.contains("AUTH PLAIN"), "{seen}");
        assert!(seen.contains("RCPT TO:<anna@example.org>"), "{seen}");
        assert!(seen.contains("geheimer Link"), "{seen}");

        // Fremde Zertifizierungsstelle, falscher Name.
        for bad in [
            Issuer::new().acceptor("localhost"),
            trusted.acceptor("example.net"),
        ] {
            let (port, seen) = serve(style, bad).await;
            assert_eq!(send(port, security).await, Err(Refused::Tls));
            let seen = seen.lock().unwrap().join("\n");
            assert!(!seen.contains("AUTH") && !seen.contains("MAIL"), "{seen}");
        }
    }

    let (port, seen) = serve(Style::Stripped, trusted.acceptor("localhost")).await;
    assert!(send(port, Security::Starttls).await.is_err());
    let seen = seen.lock().unwrap().join("\n");
    assert!(!seen.contains("AUTH") && !seen.contains("MAIL"), "{seen}");
    let _ = std::fs::remove_file(file);
}
