//! Der eigene Zugang ueber HTTPS: Das Programm nimmt Verbindungen aus dem Internet selbst an,
//! ohne Proxy davor. Eingerichtet wird er in der Verwaltung.

use std::{
    collections::HashMap,
    convert::Infallible,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    path::PathBuf,
    sync::{Arc, Mutex, Weak},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use axum::{
    body::Body,
    http::{header, HeaderValue, Request, Response, StatusCode},
    Router,
};
use hyper::{
    body::Incoming,
    server::conn::http1,
    service::{service_fn, Service},
};
use hyper_util::{
    rt::{TokioIo, TokioTimer},
    service::TowerToHyperService,
};
use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    net::{TcpListener, TcpStream},
    task::AbortHandle,
    time::{sleep, timeout},
};
use tokio_rustls::TlsAcceptor;

use crate::{
    auth::{self, Denied},
    manager::lock,
    tls::{self, Certificate, Info, Shelf, SOON},
    uptime::Monitor,
    web::{Access, Limits},
};

const KEY: &str = "door";
/// So viele Verbindungen gleichzeitig, insgesamt und von einem Anschluss.
const MOST: usize = 2000;
const MOST_EACH: usize = 64;
/// Bei IPv6 bekommt ein Kunde oft ein ganzes /48 mit 65536 Netzen.
const MOST_WIDE: usize = 4 * MOST_EACH;
/// So lange darf der Aufbau einer Verbindung dauern und der Kopf einer Anfrage.
const SHAKE: Duration = Duration::from_secs(10);
const HEAD: Duration = Duration::from_secs(15);
/// Danach endet eine Verbindung nach der laufenden Anfrage, spaetestens nach `LAST`.
const LONGEST: Duration = Duration::from_secs(600);
const LAST: Duration = Duration::from_secs(180);
const CHECK: Duration = Duration::from_secs(3600);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Nur auf dem Geraet selbst.
    #[default]
    Off,
    /// Ein Proxy davor kuemmert sich um HTTPS.
    Proxy,
    /// Dieses Programm, mit dem hochgeladenen Zertifikat.
    Own,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    mode: Mode,
    /// Wie im Browser, ohne `https://`, zum Beispiel `bots.example.org` oder mit Port.
    address: String,
    /// Dasselbe fuer die Statusseite, leer ohne.
    status: String,
    port: u16,
    /// Schickt Besucher von Port 80 zur Adresse mit HTTPS.
    redirect: bool,
    /// Nur TLS 1.3.
    strict: bool,
    /// Base64, das Zertifikat selbst ist oeffentlich.
    chain: Vec<String>,
    /// Verschluesselt.
    key: String,
}

impl Saved {
    fn names(&self) -> Vec<&str> {
        let all = [&self.address, &self.status].into_iter();
        all.filter(|name| !name.is_empty())
            .map(|name| bare(name))
            .collect()
    }

    fn ports(&self) -> Vec<(u16, bool)> {
        match (self.mode, self.redirect) {
            (Mode::Own, true) => vec![(self.port, true), (80, false)],
            (Mode::Own, false) => vec![(self.port, true)],
            _ => Vec::new(),
        }
    }
}

/// Der Name ohne Port.
fn bare(address: &str) -> &str {
    address.split(':').next().unwrap_or_default()
}

// Absichtlich kein `Debug`: enthaelt den Schluessel im Klartext.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct New {
    mode: Mode,
    #[serde(default)]
    address: String,
    #[serde(default)]
    status: String,
    #[serde(default = "https")]
    port: u16,
    #[serde(default)]
    redirect: bool,
    #[serde(default)]
    strict: bool,
    /// Fehlen beide, bleibt das vorhandene Zertifikat.
    chain: Option<String>,
    key: Option<String>,
}

fn https() -> u16 {
    443
}

#[derive(Serialize)]
pub struct View {
    pub mode: Mode,
    address: String,
    status: String,
    port: u16,
    redirect: bool,
    strict: bool,
    pub certificate: Option<Info>,
    /// Adressen aus der Umgebung lassen sich hier nicht aendern.
    fixed: bool,
    fixed_status: bool,
    /// Das Zertifikat kommt aus Dateien auf dem Server.
    files: bool,
    /// Warum der Zugang gerade nicht geht.
    pub problem: Option<String>,
}

/// Zertifikat und Schluessel, die ein Programm wie certbot auf dem Server ablegt.
type Files = Option<(PathBuf, PathBuf)>;

/// Was die Umgebung vorgibt. Es geht vor.
#[derive(Default)]
pub struct Given {
    pub address: bool,
    pub status: bool,
    pub files: Files,
    /// Nur fuer Tests: Ports oeffnen sich nur auf diesem Geraet.
    pub inside: bool,
}

pub struct Door {
    access: Weak<Access>,
    monitor: Arc<Monitor>,
    given: Given,
    /// Dashboard und Statusseite, sobald sie fertig sind.
    apps: Mutex<Option<(Router, Router)>>,
    shelf: Arc<Shelf>,
    /// Eine Aenderung nach der anderen.
    open: tokio::sync::Mutex<Vec<(u16, AbortHandle)>>,
    now: Mutex<Now>,
    places: Arc<Places>,
    /// Bremst Anfragen an die Statusseite, das Dashboard hat eine eigene.
    limits: Limits,
}

#[derive(Default)]
struct Now {
    address: String,
    status: String,
    strict: bool,
    info: Option<Info>,
    problem: Option<String>,
}

fn now() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| since.as_secs() as i64)
}

fn invalid(text: impl Into<String>) -> Denied {
    Denied::Invalid(text.into())
}

/// Eine Adresse, wie jemand sie eingibt: mit oder ohne `https://`, wahlweise mit Port.
fn address(raw: &str) -> Result<String, Denied> {
    let raw = raw.trim().to_ascii_lowercase();
    let raw = raw.strip_prefix("https://").unwrap_or(&raw);
    let raw = raw.trim_end_matches('/');
    if raw.is_empty() {
        return Ok(String::new());
    }
    let (name, port) = match raw.split_once(':') {
        Some((name, port)) => (name, Some(port)),
        None => (raw, None),
    };
    let label = |part: &str| {
        (1..=63).contains(&part.len())
            && !part.starts_with('-')
            && !part.ends_with('-')
            && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    };
    let is_name = name.len() <= 253
        && name.contains('.')
        && name.split('.').all(label)
        && name.parse::<Ipv4Addr>().is_err();
    let is_port = |port: &str| {
        !port.starts_with(['0', '+']) && port.parse::<u16>().is_ok_and(|port| port != 443)
    };
    match (is_name, port) {
        (true, None) => Ok(name.into()),
        (true, Some("443")) => Ok(name.into()),
        (true, Some(port)) if is_port(port) => Ok(raw.into()),
        _ => Err(invalid(format!(
            "„{raw}“ ist keine Adresse. Sie sieht so aus: bots.example.org"
        ))),
    }
}

impl Door {
    pub fn new(access: &Arc<Access>, monitor: Arc<Monitor>, given: Given) -> Arc<Self> {
        Arc::new(Self {
            access: Arc::downgrade(access),
            monitor,
            given,
            apps: Mutex::default(),
            shelf: Arc::default(),
            open: Default::default(),
            now: Mutex::default(),
            places: Arc::default(),
            limits: Limits::default(),
        })
    }

    fn access(&self) -> Result<Arc<Access>, Denied> {
        self.access.upgrade().ok_or(Denied::Failed)
    }

    async fn saved(&self) -> Result<Saved, Denied> {
        let found = self.access()?.auth.setting::<Saved>(KEY).await?;
        let mut saved = found.unwrap_or_default();
        if saved.port == 0 {
            saved.port = 443;
        }
        self.overrule(&mut saved);
        Ok(saved)
    }

    /// Setzt ein, was die Umgebung vorgibt.
    fn overrule(&self, saved: &mut Saved) {
        if self.given.address {
            let own = self.access.upgrade().and_then(|access| access.own());
            saved.address = own.unwrap_or_default();
            if saved.mode == Mode::Off {
                saved.mode = Mode::Proxy;
            }
        }
        if self.given.status {
            let own = self.monitor.url().unwrap_or_default();
            saved.status = own.trim_start_matches("https://").into();
        }
    }

    /// Beim Start: nimmt Verbindungen an, wenn das eingerichtet ist.
    pub async fn start(self: &Arc<Self>, dashboard: Router, status: Router) {
        *lock(&self.apps) = Some((dashboard, status));
        let mut open = self.open.lock().await;
        let done = match self.saved().await {
            Ok(saved) => self.apply(&saved, &mut open).await,
            Err(_) => Err("Die Einstellungen sind nicht lesbar.".into()),
        };
        drop(open);
        if let Err(problem) = done {
            tracing::error!("Der Zugang über HTTPS geht nicht: {problem}");
            lock(&self.now).problem = Some(problem);
        }
        let door = Arc::downgrade(self);
        tokio::spawn(async move {
            loop {
                sleep(CHECK).await;
                match door.upgrade() {
                    Some(door) => door.look_after().await,
                    None => return,
                }
            }
        });
    }

    /// Liest neue Dateien ein, versucht es nach einem Fehler noch einmal und erinnert rechtzeitig.
    async fn look_after(self: &Arc<Self>) {
        let failed = lock(&self.now).problem.is_some();
        if self.given.files.is_some() || failed {
            let mut open = self.open.lock().await;
            if let Ok(saved) = self.saved().await {
                let done = self.apply(&saved, &mut open).await;
                if let Err(problem) = &done {
                    tracing::warn!("Der Zugang über HTTPS geht nicht: {problem}");
                }
                lock(&self.now).problem = done.err();
            }
        }
        let info = lock(&self.now).info.clone();
        if let Some(info) = info {
            let left = info.until - now();
            // Einmal am Tag, nicht in jeder Stunde.
            if left < SOON && left.rem_euclid(86_400) < CHECK.as_secs() as i64 {
                let days = left.max(0) / 86_400;
                tracing::warn!("Das Zertifikat läuft in {days} Tagen ab, lade ein neues hoch");
            }
        }
    }

    fn certificate(&self, saved: &Saved) -> Result<Certificate, String> {
        let names = saved.names();
        if let Some((chain, key)) = &self.given.files {
            let read = |file: &PathBuf| {
                std::fs::read_to_string(file).map_err(|e| format!("{file:?} ist nicht lesbar: {e}"))
            };
            return Certificate::read(&read(chain)?, &read(key)?, &names, now());
        }
        if saved.chain.is_empty() {
            return Err("Es fehlt noch ein Zertifikat.".into());
        }
        Certificate::unpack(&saved.chain, &saved.key, &names, now())
    }

    /// Stellt alles so ein, wie es in `saved` steht. Bei einem Fehler bleibt, was vorher war.
    async fn apply(
        self: &Arc<Self>,
        saved: &Saved,
        open: &mut Vec<(u16, AbortHandle)>,
    ) -> Result<(), String> {
        let certificate = match saved.mode {
            Mode::Own => Some(self.certificate(saved)?),
            _ => None,
        };
        let ports = saved.ports();
        let mut fresh = Vec::new();
        for (port, encrypted) in ports.iter().copied() {
            if !open.iter().any(|(known, _)| *known == port) {
                fresh.push((port, encrypted, listen(port, self.given.inside).await?));
            }
        }
        // Ab hier kann nichts mehr scheitern.
        open.retain(|(port, task)| {
            let stays = ports.iter().any(|(wanted, _)| wanted == port);
            if !stays {
                task.abort();
            }
            stays
        });
        let names = saved.names();
        self.shelf
            .put(certificate.as_ref().map(|c| (c, &names[..])));
        *lock(&self.now) = Now {
            address: saved.address.clone(),
            status: saved.status.clone(),
            strict: saved.strict,
            info: certificate.map(|c| c.info),
            problem: None,
        };
        let on =
            |name: &String| (saved.mode != Mode::Off && !name.is_empty()).then(|| name.clone());
        if let (false, Some(access)) = (self.given.address, self.access.upgrade()) {
            access.move_to(on(&saved.address));
        }
        if !self.given.status {
            let url = on(&saved.status).map(|name| format!("https://{name}"));
            self.monitor.move_to(url);
        }
        for (port, encrypted, listeners) in fresh {
            for listener in listeners {
                let task = tokio::spawn(self.clone().accept(listener, encrypted));
                open.push((port, task.abort_handle()));
            }
            tracing::info!("Port {port} ist offen");
        }
        Ok(())
    }

    pub async fn view(&self) -> Result<View, Denied> {
        let saved = self.saved().await?;
        let now = lock(&self.now);
        // Ein vorhandenes Zertifikat zeigt die Seite auch, wenn es gerade nicht benutzt wird.
        let certificate = now.info.clone().or_else(|| {
            let kept = self.certificate(&Saved {
                address: String::new(),
                status: String::new(),
                ..saved.clone()
            });
            kept.ok().map(|kept| kept.info)
        });
        Ok(View {
            certificate,
            mode: saved.mode,
            address: saved.address,
            status: saved.status,
            port: saved.port,
            redirect: saved.redirect,
            strict: saved.strict,
            fixed: self.given.address,
            fixed_status: self.given.status,
            files: self.given.files.is_some(),
            problem: now.problem.clone(),
        })
    }

    pub async fn set(self: &Arc<Self>, new: New) -> Result<(), Denied> {
        let mut open = self.open.lock().await;
        let old = self.saved().await?;
        let mut saved = Saved {
            mode: new.mode,
            address: address(&new.address)?,
            status: address(&new.status)?,
            port: new.port,
            redirect: new.redirect,
            strict: new.strict,
            chain: old.chain,
            key: old.key,
        };
        self.overrule(&mut saved);
        if saved.mode != Mode::Off && saved.address.is_empty() {
            return Err(invalid(
                "Gib die Adresse an, unter der das Dashboard erreichbar sein soll.",
            ));
        }
        if !saved.status.is_empty() && saved.status == saved.address {
            let text = "Die Statusseite braucht eine andere Adresse als das Dashboard, zum Beispiel status.example.org.";
            return Err(invalid(text));
        }
        let taken = [crate::web::PORT, crate::web::STATUS_PORT];
        if saved.port == 0 || taken.contains(&saved.port) || saved.redirect && saved.port == 80 {
            return Err(invalid(format!("Port {} geht dafür nicht.", saved.port)));
        }
        match (new.chain, new.key) {
            (None, None) => {}
            (Some(chain), Some(key)) => {
                Certificate::read(&chain, &key, &saved.names(), now()).map_err(invalid)?;
                let packed = Certificate::pack(&chain, &key).ok_or(Denied::Failed)?;
                (saved.chain, saved.key) = packed;
            }
            _ => {
                return Err(invalid(
                    "Zertifikat und Schlüssel gehören zusammen. Wähle beide Dateien.",
                ))
            }
        }
        self.apply(&saved, &mut open).await.map_err(invalid)?;
        self.access()?.auth.set_setting(KEY, Some(&saved)).await
    }

    /// Vergisst Zertifikat und Schluessel und schliesst den eigenen Zugang.
    pub async fn forget(self: &Arc<Self>) -> Result<(), Denied> {
        let mut open = self.open.lock().await;
        let mut saved = Saved {
            chain: Vec::new(),
            key: String::new(),
            ..self.saved().await?
        };
        if saved.mode == Mode::Own && self.given.files.is_none() {
            saved.mode = Mode::Off;
            self.overrule(&mut saved);
        }
        self.apply(&saved, &mut open).await.map_err(invalid)?;
        self.access()?.auth.set_setting(KEY, Some(&saved)).await
    }

    async fn accept(self: Arc<Self>, listener: TcpListener, encrypted: bool) {
        let config = |strict| tls::config(self.shelf.clone(), strict).map(TlsAcceptor::from);
        let (usual, strict) = match (config(false), config(true)) {
            (Ok(usual), Ok(strict)) => (usual, strict),
            (Err(e), _) | (_, Err(e)) => {
                return tracing::error!("Verschlüsselung nicht verfügbar: {e}")
            }
        };
        loop {
            let Ok((stream, from)) = listener.accept().await else {
                // Zum Beispiel zu viele offene Dateien. Sofort weiterzumachen, hielte einen Kern auf.
                sleep(Duration::from_millis(100)).await;
                continue;
            };
            let from = from.ip().to_canonical();
            let Some(place) = self.places.take(auth::source(&from.to_string())) else {
                continue;
            };
            // Bei jeder Verbindung neu, damit der Schalter sofort gilt.
            let config = match lock(&self.now).strict {
                true => strict.clone(),
                false => usual.clone(),
            };
            let door = self.clone();
            tokio::spawn(async move {
                let _place = place;
                let _ = stream.set_nodelay(true);
                match encrypted {
                    true => door.welcome(stream, config, from).await,
                    false => door.send_on(stream).await,
                }
            });
        }
    }

    async fn welcome(self: Arc<Self>, stream: TcpStream, config: TlsAcceptor, from: IpAddr) {
        let Ok(Ok(stream)) = timeout(SHAKE, config.accept(stream)).await else {
            return;
        };
        let Some((dashboard, status)) = lock(&self.apps).clone() else {
            return;
        };
        let dashboard = TowerToHyperService::new(dashboard);
        let status = TowerToHyperService::new(status);
        // Nur eine Adresse, die sich nicht erfinden laesst.
        let visitor = HeaderValue::try_from(from.to_string());
        let source = auth::source(&from.to_string());
        let service = service_fn(move |mut req: Request<Incoming>| {
            let h = req.headers_mut();
            for name in [
                "x-forwarded-for",
                "x-forwarded-host",
                "x-forwarded-proto",
                "x-real-ip",
                "forwarded",
            ] {
                h.remove(name);
            }
            if let Ok(visitor) = &visitor {
                h.insert("x-forwarded-for", visitor.clone());
            }
            let to_status = self.is_status(&req);
            let allowed = !to_status || self.limits.allow(&source, false);
            let app = if to_status { &status } else { &dashboard };
            let answer = allowed.then(|| app.call(req));
            async move {
                let mut res = match answer {
                    Some(answer) => answer.await?,
                    None => crate::web::error_page(StatusCode::TOO_MANY_REQUESTS, ""),
                };
                let value = HeaderValue::from_static("max-age=63072000");
                res.headers_mut()
                    .insert(header::STRICT_TRANSPORT_SECURITY, value);
                Ok::<_, Infallible>(res)
            }
        });
        talk(stream, service).await;
    }

    fn is_status(&self, req: &Request<Incoming>) -> bool {
        let host = req.headers().get(header::HOST);
        let now = lock(&self.now);
        !now.status.is_empty()
            && host.is_some_and(|h| h.as_bytes().eq_ignore_ascii_case(now.status.as_bytes()))
    }

    /// Ohne Verschluesselung gibt es nur den Hinweis auf die richtige Adresse.
    async fn send_on(self: Arc<Self>, stream: TcpStream) {
        let service = service_fn(move |req: Request<Incoming>| {
            let host = req.headers().get(header::HOST);
            let host = host.and_then(|h| h.to_str().ok()).map(bare).unwrap_or("");
            let now = lock(&self.now);
            let known = [&now.address, &now.status]
                .into_iter()
                .find(|own| !own.is_empty() && bare(own).eq_ignore_ascii_case(host));
            let path = req.uri().path_and_query().map(|path| path.as_str());
            let path = path.filter(|path| path.starts_with('/')).unwrap_or("/");
            let to =
                known.and_then(|own| HeaderValue::try_from(format!("https://{own}{path}")).ok());
            let mut res = Response::new(Body::empty());
            match to {
                Some(to) => {
                    *res.status_mut() = StatusCode::PERMANENT_REDIRECT;
                    res.headers_mut().insert(header::LOCATION, to);
                }
                None => *res.status_mut() = StatusCode::NOT_FOUND,
            }
            async move { Ok::<_, Infallible>(res) }
        });
        talk(stream, service).await;
    }
}

/// Beantwortet Anfragen, bis eine Seite aufhoert oder zu lange braucht.
async fn talk<S, F>(stream: S, service: F)
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    F: Service<Request<Incoming>, Response = Response<Body>, Error = Infallible>,
{
    let talk = http1::Builder::new()
        .timer(TokioTimer::new())
        .header_read_timeout(HEAD)
        .max_buf_size(32 * 1024)
        .serve_connection(TokioIo::new(stream), service);
    let mut talk = std::pin::pin!(talk);
    if timeout(LONGEST, talk.as_mut()).await.is_err() {
        talk.as_mut().graceful_shutdown();
        let _ = timeout(LAST, talk).await;
    }
}

/// Alle Adressen dieses Geraets, IPv6 und IPv4. Unter Linux nimmt IPv6 beides an.
async fn listen(port: u16, inside: bool) -> Result<Vec<TcpListener>, String> {
    let (six, four) = match inside {
        true => (Ipv6Addr::LOCALHOST, Ipv4Addr::LOCALHOST),
        false => (Ipv6Addr::UNSPECIFIED, Ipv4Addr::UNSPECIFIED),
    };
    let six = TcpListener::bind(SocketAddr::from((six, port))).await;
    let four = TcpListener::bind(SocketAddr::from((four, port))).await;
    match (six, four) {
        (Ok(six), Ok(four)) => Ok(vec![six, four]),
        (Ok(six), Err(_)) if !cfg!(windows) && !inside => Ok(vec![six]),
        (Err(_), Ok(four)) => Ok(vec![four]),
        (_, Err(e)) => Err(match e.kind() {
            std::io::ErrorKind::AddrInUse => {
                format!("Port {port} ist schon belegt, vielleicht von einem anderen Webserver.")
            }
            std::io::ErrorKind::PermissionDenied => format!(
                "Port {port} darf dieses Programm nicht öffnen. Unter Linux brauchen Ports unter 1024 ein eigenes Recht, die Anleitung sagt, welches."
            ),
            _ => format!("Port {port} lässt sich nicht öffnen: {e}"),
        }),
    }
}

/// Zaehlt offene Verbindungen.
#[derive(Default)]
struct Places(Mutex<Open>);

#[derive(Default)]
struct Open {
    all: usize,
    /// Nach Netz, bei IPv6 auch nach dem groesseren.
    by: HashMap<String, usize>,
}

struct Place(Arc<Places>, Vec<String>);

impl Places {
    fn take(self: &Arc<Self>, source: String) -> Option<Place> {
        let mut open = lock(&self.0);
        let wide = auth::wider(&source).map(|wide| (wide, MOST_WIDE));
        let nets: Vec<_> = [(source, MOST_EACH)].into_iter().chain(wide).collect();
        let is_full = |(net, most): &(String, usize)| open.by.get(net).is_some_and(|n| n >= most);
        if open.all >= MOST || nets.iter().any(is_full) {
            return None;
        }
        open.all += 1;
        let nets: Vec<_> = nets.into_iter().map(|(net, _)| net).collect();
        for net in &nets {
            *open.by.entry(net.clone()).or_default() += 1;
        }
        drop(open);
        Some(Place(self.clone(), nets))
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut open = lock(&self.0 .0);
        open.all -= 1;
        for net in &self.1 {
            match open.by.get_mut(net) {
                Some(count) if *count > 1 => *count -= 1,
                _ => {
                    open.by.remove(net);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_names_with_an_optional_port() {
        for (raw, expected) in [
            ("https://Bots.Example.org/", "bots.example.org"),
            (" bots.example.org:443 ", "bots.example.org"),
            ("bots.example.org:8443", "bots.example.org:8443"),
            ("", ""),
        ] {
            assert_eq!(address(raw).ok().as_deref(), Some(expected), "{raw}");
        }
        for bad in [
            "http://bots.example.org",
            "bots",
            "203.0.113.7",
            "bots.example.org/x",
            "bots.example.org:0",
            "bots.example.org:99999",
            "bots.example.org:+80",
            "-a.example.org",
            "a..org",
            "a b.org",
            "[2001:db8::1]",
            "böts.example.org",
            "a.example.org\r\nx: y",
        ] {
            assert!(address(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn connections_are_counted_per_source() {
        let places = Arc::<Places>::default();
        let one = || places.take("192.0.2.1".into());
        let mut all: Vec<_> = (0..MOST_EACH).map(|_| one().unwrap()).collect();
        assert!(one().is_none() && places.take("192.0.2.2".into()).is_some());
        all.pop();
        assert!(one().is_some());
        all.clear();
        {
            let open = lock(&places.0);
            assert!(open.all == 0 && open.by.is_empty());
        }
        // Viele Netze aus demselben /48 zaehlen zusammen.
        let net = |n: usize| places.take(auth::source(&format!("2001:db8:1:{:x}::1", n % 32)));
        let wide: Vec<_> = (0..MOST_WIDE).map(|n| net(n).unwrap()).collect();
        assert!(net(40).is_none());
        assert!(places.take(auth::source("2001:db8:2::1")).is_some());
        drop(wide);
        assert!(net(40).is_some() && lock(&places.0).by.is_empty());
        let _all: Vec<_> = (0..MOST)
            .map(|n| places.take(n.to_string()).unwrap())
            .collect();
        assert!(places.take("x".into()).is_none());
    }
}
