//! Bots auf mehrere Prozesse verteilen.
//!
//! Der Hauptprozess behaelt Dashboard, Konten und die Messung der Verfuegbarkeit. Die
//! Bots laufen in Arbeitern: Das ist dasselbe Programm, jeder mit einem Teil der Bots
//! und derselben Datenbank. Stuerzt einer ab, laufen die Bots der anderen weiter.
//!
//! Beide Seiten sprechen HTTP ueber localhost. Den Schluessel dafuer bekommt ein
//! Arbeiter ueber die Standardeingabe. Schliesst sie sich, gibt es den Hauptprozess
//! nicht mehr, und der Arbeiter trennt seine Bots, speichert und endet.

use std::{
    collections::{HashMap, HashSet},
    io::{self, BufRead, Read, Write},
    net::Ipv4Addr,
    path::PathBuf,
    process::Stdio,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::{
    body::Bytes,
    http::{header, HeaderValue, Method, StatusCode},
};
use futures::future::join_all;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, Command},
    sync::{oneshot, watch},
    task::JoinHandle,
};

use crate::{
    auth,
    discord::DiscordConnector,
    journal,
    manager::{
        self, lock, Bot, BotView, CreateBot, Facts, Manager, ManagerError, SetToken, Status,
        Wanted, Watch,
    },
    metrics, secret,
    state::{self, Db},
    web,
};

/// Damit startet sich das Programm selbst als Arbeiter.
pub const ARGUMENT: &str = "arbeiter";
pub const MAX_WORKERS: usize = 32;
/// Traegt den Schluessel jeder Anfrage an einen Arbeiter.
pub const HEADER: &str = "x-bmi-worker";
/// Nummer des Gastes bei Discord, fuer den der Arbeiter handelt.
pub const GUEST: &str = "x-bmi-guest";
/// Name des Kontos oder Gastes, als Hexzahlen, siehe `web::actions`.
pub const NAME: &str = "x-bmi-name";
/// So lange gilt eine Liste, bevor der Arbeiter wieder gefragt wird.
const FRESH: Duration = Duration::from_millis(500);
const READY: Duration = Duration::from_secs(60);
const CLOSE: Duration = Duration::from_secs(40);
const PING: Duration = Duration::from_secs(10);
/// Nach so vielen Pings ohne Antwort haengt ein Arbeiter und wird ersetzt.
const MISSED: u32 = 6;
const FIRST_WAIT: Duration = Duration::from_secs(1);
const LONGEST_WAIT: Duration = Duration::from_secs(60);
const RESTARTING: &str = "Der Prozess dieses Bots startet gerade neu.";

/// Fuer wen der Arbeiter handelt. Der Hauptprozess hat die Anmeldung geprueft.
#[derive(Default)]
pub struct Acting {
    /// Nummer eines Gastes bei Discord.
    pub guest: Option<u64>,
    pub name: Option<String>,
}

/// Alle Bots, gleich wo sie laufen.
#[derive(Clone)]
pub enum Bots {
    One(Arc<Manager>),
    Many(Arc<Fleet>),
}

impl From<Arc<Manager>> for Bots {
    fn from(manager: Arc<Manager>) -> Self {
        Self::One(manager)
    }
}

impl From<Arc<Fleet>> for Bots {
    fn from(fleet: Arc<Fleet>) -> Self {
        Self::Many(fleet)
    }
}

impl Bots {
    pub async fn list(&self) -> Vec<BotView> {
        match self {
            Self::One(m) => m.list(),
            Self::Many(f) => f.all().await.into_iter().map(|bot| bot.view).collect(),
        }
    }

    pub async fn watch(&self) -> Vec<Watch> {
        match self {
            Self::One(m) => m.watch(),
            Self::Many(f) => f.all().await.into_iter().map(Watch::from).collect(),
        }
    }

    /// Die neuesten Warnungen und Fehler aller Bots oder nur dieser.
    pub async fn notes(&self, own: Option<HashSet<String>>, wanted: Wanted) -> Vec<Value> {
        match self {
            Self::One(m) => m.notes(own.as_ref(), wanted),
            Self::Many(f) => {
                let body = json!((own, wanted));
                let ask = |n| f.ask_json(n, "/notes", &body);
                let all = join_all((0..f.workers.len()).map(ask)).await;
                // Startet ein Arbeiter gerade neu, fehlen nur seine Eintraege.
                let all = all.into_iter().flatten().filter(|a| a.status.is_success());
                let all = all.filter_map(|a| serde_json::from_slice::<Vec<Value>>(&a.body).ok());
                manager::newest(all.flatten().collect(), wanted.most())
            }
        }
    }

    pub async fn name(&self, id: &str) -> Result<String, ManagerError> {
        match self {
            Self::One(m) => Ok(m.get(id)?.config().name.clone()),
            Self::Many(f) => {
                let bots = f.seen(f.place(id)?).await.into_iter();
                let bot = bots.map(|bot| bot.view).find(|bot| bot.id == id);
                bot.map(|bot| bot.name).ok_or(ManagerError::NotFound)
            }
        }
    }

    pub async fn create(&self, req: CreateBot) -> Result<BotView, ManagerError> {
        match self {
            Self::One(m) => m.create(req),
            Self::Many(f) => f.create(req).await,
        }
    }

    pub async fn delete(&self, id: &str) -> Result<(), ManagerError> {
        match self {
            Self::One(m) => m.delete(id).await,
            Self::Many(f) => f.delete(id).await,
        }
    }

    /// Arbeiter speichern jede Aenderung, bevor sie antworten.
    pub async fn save(&self) -> bool {
        match self {
            Self::One(m) => m.save().await,
            Self::Many(_) => true,
        }
    }

    /// Trennt alle Bots und speichert sie.
    pub async fn close(&self) {
        match self {
            Self::One(m) => {
                m.stop_all().await;
                m.save().await;
                m.save_journals(true).await;
                m.save_metrics().await;
            }
            Self::Many(f) => f.close().await,
        }
    }
}

/// Ein Bot, wie ihn sein Arbeiter meldet.
#[derive(Clone, Serialize, Deserialize)]
pub struct Seen {
    pub view: BotView,
    /// Soll laufen, siehe `Watch`.
    pub wanted: bool,
    pub facts: Facts,
}

impl From<Seen> for Watch {
    fn from(seen: Seen) -> Self {
        let (view, wanted, facts) = (seen.view, seen.wanted, seen.facts);
        Self {
            facts,
            id: view.id,
            name: view.name,
            wanted,
            status: view.status,
            error: view.error,
        }
    }
}

/// Erste Zeile auf der Standardeingabe eines Arbeiters.
#[derive(Serialize, Deserialize)]
struct Start {
    file: PathBuf,
    number: usize,
    bots: Vec<String>,
    secret: String,
    api: Option<String>,
}

#[derive(Default)]
struct Worker {
    /// Adresse und Prozessnummer, solange er laeuft.
    link: Mutex<Option<(String, u32)>>,
    /// Zuletzt gemeldete Bots und wann das war.
    seen: tokio::sync::Mutex<(Option<Instant>, Vec<Seen>)>,
}

async fn closed(closing: &mut watch::Receiver<bool>) {
    let _ = closing.wait_for(|closing| *closing).await;
}

pub struct Answer {
    pub status: StatusCode,
    pub kind: Option<HeaderValue>,
    pub body: Bytes,
}

impl Answer {
    fn error(&self) -> ManagerError {
        let body: Value = serde_json::from_slice(&self.body).unwrap_or_default();
        let text = body["error"].as_str().unwrap_or(RESTARTING).to_owned();
        match self.status {
            StatusCode::NOT_FOUND => ManagerError::NotFound,
            StatusCode::CONFLICT => ManagerError::Conflict(text),
            StatusCode::BAD_REQUEST => ManagerError::Invalid(text),
            _ => ManagerError::Unavailable(text),
        }
    }
}

pub struct Fleet {
    file: PathBuf,
    program: PathBuf,
    /// Siehe `DiscordConnector::api`.
    api: Option<String>,
    secret: String,
    http: reqwest::Client,
    workers: Vec<Worker>,
    /// Jeder Bot und sein Arbeiter, in der Reihenfolge der Anzeige.
    places: Mutex<Vec<(String, usize)>>,
    /// Haelt neue Tokens auseinander: Zwei Arbeiter sehen einander nicht.
    tokens: tokio::sync::Mutex<()>,
    closing: watch::Sender<bool>,
    tasks: Mutex<Vec<JoinHandle<()>>>,
    db: Arc<Mutex<Db>>,
    readings: metrics::Pending,
}

impl Fleet {
    /// Oeffnet die Datenbank, verteilt die Bots und startet die Arbeiter.
    pub async fn start(
        file: PathBuf,
        count: usize,
        program: PathBuf,
        api: Option<String>,
    ) -> Result<Arc<Self>, state::Error> {
        secret::prepare();
        let path = file.clone();
        let (db, saved) = manager::blocking(move || Db::open(&path)).await??;
        db.load_journal("", journal::program());
        let count = count.clamp(1, MAX_WORKERS);
        let mut workers: Vec<_> = (0..count).map(|_| Worker::default()).collect();
        let mut places = vec![];
        // Laufende und gestoppte Bots getrennt reihum, damit jeder gleich viel arbeitet.
        let mut next = [0, 0];
        for (saved, store) in saved {
            let (id, wanted) = (saved.id.clone(), saved.running);
            let next = &mut next[usize::from(wanted)];
            let place = *next % count;
            *next += 1;
            if let Ok(bot) = Bot::load(saved, store) {
                let view = bot.view();
                let seen = &mut workers[place].seen.get_mut().1;
                let facts = Facts::default();
                seen.push(Seen {
                    view,
                    wanted,
                    facts,
                });
            }
            places.push((id, place));
        }
        let http = reqwest::Client::builder()
            .no_proxy()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(120))
            .build()
            .map_err(|e| state::Error::Other(e.to_string()))?;
        let fleet = Arc::new(Self {
            file,
            program,
            api,
            secret: auth::random().map_err(|_| state::Error::Other("Kein Zufall".into()))?,
            http,
            workers,
            places: Mutex::new(places),
            tokens: Default::default(),
            closing: watch::channel(false).0,
            tasks: Default::default(),
            db: Arc::new(Mutex::new(db)),
            readings: metrics::Pending::default(),
        });
        let mut ready = vec![];
        for n in 0..count {
            let (tell, told) = oneshot::channel();
            ready.push(tokio::time::timeout(READY, told));
            let task = tokio::spawn(fleet.clone().keep(n, tell));
            lock(&fleet.tasks).push(task);
        }
        join_all(ready).await;
        tokio::spawn(manager::keep_backups(fleet.db.clone()));
        // Die Bots messen ihre Arbeiter, hier geht es nur um das Geraet und diesen Prozess.
        tokio::spawn(metrics::measure(
            fleet.db.clone(),
            Vec::new,
            metrics::MAIN,
            fleet.readings.clone(),
        ));
        let db = fleet.db.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(10)).await;
                let program = (String::new(), journal::program().clone());
                manager::write_journals(db.clone(), vec![program]).await;
            }
        });
        Ok(fleet)
    }

    /// Prozessnummern der Arbeiter, `None`: startet gerade.
    pub fn processes(&self) -> Vec<Option<u32>> {
        let links = self.workers.iter().map(|w| lock(&w.link).clone());
        links.map(|link| link.map(|(_, pid)| pid)).collect()
    }

    /// Haelt einen Arbeiter am Leben, bis das Programm endet.
    async fn keep(self: Arc<Self>, n: usize, ready: oneshot::Sender<()>) {
        let mut ready = Some(ready);
        let mut closing = self.closing.subscribe();
        let mut wait = FIRST_WAIT;
        loop {
            let began = Instant::now();
            let launched = tokio::select! {
                launched = self.launch(n) => launched,
                _ = closed(&mut closing) => return,
            };
            match launched {
                Ok((child, input)) => {
                    if let Some(ready) = ready.take() {
                        let _ = ready.send(());
                    }
                    self.attend(n, child, input, &mut closing).await;
                    *lock(&self.workers[n].link) = None;
                    self.forget(n).await;
                }
                Err(e) => tracing::error!("Prozess {} startet nicht: {e}", n + 1),
            }
            if began.elapsed() > 5 * LONGEST_WAIT {
                wait = FIRST_WAIT;
            }
            tokio::select! {
                _ = tokio::time::sleep(wait) => {}
                _ = closed(&mut closing) => return,
            }
            wait = (wait * 2).min(LONGEST_WAIT);
        }
    }

    async fn launch(&self, n: usize) -> io::Result<(Child, ChildStdin)> {
        let bots = lock(&self.places).clone().into_iter();
        let start = Start {
            file: self.file.clone(),
            number: n + 1,
            bots: bots.filter(|(_, at)| *at == n).map(|(id, _)| id).collect(),
            secret: self.secret.clone(),
            api: self.api.clone(),
        };
        // Bricht der Start ab, endet auch der Prozess.
        let mut child = Command::new(&self.program)
            .arg(ARGUMENT)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;
        let missing = || io::Error::other("Er endete, bevor er bereit war.");
        let mut input = child.stdin.take().ok_or_else(missing)?;
        let output = child.stdout.take().ok_or_else(missing)?;
        let pid = child.id().ok_or_else(missing)?;
        let mut line = serde_json::to_vec(&start)?;
        line.push(b'\n');
        input.write_all(&line).await?;
        input.flush().await?;
        let mut port = String::new();
        let mut output = BufReader::new(output);
        tokio::time::timeout(READY, output.read_line(&mut port)).await??;
        let port: u16 = port.trim().parse().map_err(|_| missing())?;
        *lock(&self.workers[n].link) = Some((format!("http://127.0.0.1:{port}"), pid));

        // Was er nicht hat, wurde kurz vor einem Absturz noch geloescht.
        self.forget(n).await;
        if let Ok(seen) = self.fetch(n).await {
            let has = |id: &str| seen.iter().any(|bot| bot.view.id == id);
            lock(&self.places).retain(|(id, at)| *at != n || has(id));
        }
        Ok((child, input))
    }

    /// Kehrt zurueck, wenn der Prozess beendet ist.
    async fn attend(
        &self,
        n: usize,
        mut child: Child,
        input: ChildStdin,
        closing: &mut watch::Receiver<bool>,
    ) {
        let mut missed = 0;
        loop {
            tokio::select! {
                status = child.wait() => {
                    let status = status.map_or_else(|e| e.to_string(), |s| s.to_string());
                    tracing::error!("Prozess {} ist unerwartet beendet: {status}", n + 1);
                    return;
                }
                _ = closed(closing) => {
                    drop(input);
                    if tokio::time::timeout(CLOSE, child.wait()).await.is_err() {
                        tracing::error!("Prozess {} endet nicht und wird abgebrochen", n + 1);
                        let _ = child.kill().await;
                    }
                    return;
                }
                _ = tokio::time::sleep(PING) => {}
            }
            let ping = self.ask(n, Method::GET, "/alive", None, Bytes::new());
            match tokio::time::timeout(PING / 2, ping).await {
                Ok(Ok(_)) => missed = 0,
                _ => missed += 1,
            }
            if missed >= MISSED {
                tracing::error!("Prozess {} antwortet nicht mehr und wird ersetzt", n + 1);
                let _ = child.kill().await;
                return;
            }
        }
    }

    pub async fn close(&self) {
        self.closing.send_replace(true);
        let tasks = std::mem::take(&mut *lock(&self.tasks));
        join_all(tasks).await;
        metrics::finish(self.db.clone(), Vec::new(), &self.readings).await;
    }

    async fn ask(
        &self,
        n: usize,
        method: Method,
        path: &str,
        kind: Option<HeaderValue>,
        body: Bytes,
    ) -> Result<Answer, ManagerError> {
        self.ask_for(n, method, path, kind, Acting::default(), body)
            .await
    }

    async fn ask_for(
        &self,
        n: usize,
        method: Method,
        path: &str,
        kind: Option<HeaderValue>,
        acting: Acting,
        body: Bytes,
    ) -> Result<Answer, ManagerError> {
        let unavailable = || ManagerError::Unavailable(RESTARTING.into());
        let link = lock(&self.workers[n].link).clone();
        let url = link.ok_or_else(unavailable)?.0 + path;
        // Der Arbeiter muss denselben Weg sehen, fuer den die Rechte geprueft sind.
        let url = reqwest::Url::parse(&url).map_err(|_| unavailable())?;
        if url.path() != path || url.query().is_some() {
            return Err(ManagerError::NotFound);
        }
        let mut req = self.http.request(method, url).header(HEADER, &self.secret);
        if let Some(kind) = kind {
            req = req.header(header::CONTENT_TYPE, kind);
        }
        if let Some(guest) = acting.guest {
            req = req.header(GUEST, guest);
        }
        if let Some(name) = acting.name {
            req = req.header(NAME, web::actions::Named::pack(&name));
        }
        // Der Fehlertext enthielte die Adresse, der Grund ist fast immer ein Neustart.
        let res = req.body(body).send().await.map_err(|_| unavailable())?;
        Ok(Answer {
            status: res.status(),
            kind: res.headers().get(header::CONTENT_TYPE).cloned(),
            body: res.bytes().await.map_err(|_| unavailable())?,
        })
    }

    async fn ask_json(&self, n: usize, path: &str, body: &Value) -> Result<Answer, ManagerError> {
        let kind = HeaderValue::from_static("application/json");
        let body = body.to_string().into();
        self.ask(n, Method::POST, path, Some(kind), body).await
    }

    async fn fetch(&self, n: usize) -> Result<Vec<Seen>, ManagerError> {
        let ask = self.ask(n, Method::GET, "/state", None, Bytes::new());
        let answer = tokio::time::timeout(PING, ask).await;
        let answer = answer.map_err(|_| ManagerError::Unavailable(RESTARTING.into()))??;
        serde_json::from_slice(&answer.body).map_err(|_| answer.error())
    }

    /// Die Bots eines Arbeiters. Antwortet er nicht, gilt der letzte bekannte Stand.
    async fn seen(&self, n: usize) -> Vec<Seen> {
        // Wer gleichzeitig fragt, wartet hier auf dieselbe Antwort.
        let mut cache = self.workers[n].seen.lock().await;
        if cache.0.is_some_and(|at| at.elapsed() < FRESH) {
            return cache.1.clone();
        }
        match self.fetch(n).await {
            Ok(seen) => *cache = (Some(Instant::now()), seen),
            Err(_) => {
                cache.0 = None;
                for bot in cache.1.iter_mut().filter(|bot| bot.wanted) {
                    bot.view.status = Status::Reconnecting;
                    bot.view.error = Some(RESTARTING.into());
                }
            }
        }
        cache.1.clone()
    }

    async fn forget(&self, n: usize) {
        self.workers[n].seen.lock().await.0 = None;
    }

    async fn all(&self) -> Vec<Seen> {
        let all = join_all((0..self.workers.len()).map(|n| self.seen(n))).await;
        let all = all.into_iter().flatten();
        let mut all: HashMap<_, _> = all.map(|bot| (bot.view.id.clone(), bot)).collect();
        let places = lock(&self.places);
        places.iter().filter_map(|(id, _)| all.remove(id)).collect()
    }

    fn place(&self, id: &str) -> Result<usize, ManagerError> {
        let places = lock(&self.places);
        let found = places.iter().find(|(bot, _)| bot == id);
        found.map(|(_, at)| *at).ok_or(ManagerError::NotFound)
    }

    /// Fragt alle Arbeiter ausser `own`, der prueft selbst.
    async fn check_unused(&self, token: &str, own: usize) -> Result<(), ManagerError> {
        let body = json!({ "token": token });
        let others = (0..self.workers.len()).filter(|n| *n != own);
        let asked = others.map(|n| self.ask_json(n, "/used", &body));
        for answer in join_all(asked).await {
            match &answer?.body[..] {
                b"false" => {}
                b"true" => return Err(manager::token_in_use()),
                _ => return Err(ManagerError::Unavailable(RESTARTING.into())),
            }
        }
        Ok(())
    }

    /// Gibt eine Anfrage an den Arbeiter dieses Bots weiter.
    pub async fn pass_on(
        &self,
        id: &str,
        method: Method,
        path: &str,
        kind: Option<HeaderValue>,
        acting: Acting,
        body: Bytes,
    ) -> Result<Answer, ManagerError> {
        let n = self.place(id)?;
        let mut _alone = None;
        if method == Method::PUT && path.ends_with("/token") {
            // Unlesbares lehnt der Arbeiter mit dem passenden Text ab.
            if let Ok(req) = serde_json::from_slice::<SetToken>(&body) {
                _alone = Some(self.tokens.lock().await);
                self.check_unused(&req.token, n).await?;
            }
        }
        let changes = method != Method::GET;
        let answer = self.ask_for(n, method, path, kind, acting, body).await;
        if changes {
            self.forget(n).await;
        }
        answer
    }

    async fn create(&self, req: CreateBot) -> Result<BotView, ManagerError> {
        let _alone = self.tokens.lock().await;
        let mut load = vec![0; self.workers.len()];
        for (_, at) in lock(&self.places).iter() {
            load[*at] += 1;
        }
        let up = |n: &usize| lock(&self.workers[*n].link).is_some();
        let least = (0..load.len()).filter(up).min_by_key(|n| load[*n]);
        let n = least.ok_or_else(|| ManagerError::Unavailable(RESTARTING.into()))?;
        let mut body = json!({"name": req.name, "modules": req.modules, "rules": req.rules});
        if let Some(token) = &req.token {
            self.check_unused(token, n).await?;
            body["token"] = json!(token);
        }
        let answer = self.ask_json(n, "/bots", &body).await?;
        let Ok(bot) = serde_json::from_slice::<BotView>(&answer.body) else {
            return Err(answer.error());
        };
        lock(&self.places).push((bot.id.clone(), n));
        self.forget(n).await;
        Ok(bot)
    }

    async fn delete(&self, id: &str) -> Result<(), ManagerError> {
        let n = self.place(id)?;
        let path = format!("/api/bots/{id}");
        let answer = self.ask(n, Method::DELETE, &path, None, Bytes::new());
        let answer = answer.await?;
        if !answer.status.is_success() && answer.status != StatusCode::NOT_FOUND {
            return Err(answer.error());
        }
        lock(&self.places).retain(|(bot, _)| bot != id);
        self.forget(n).await;
        Ok(())
    }
}

/// Der ganze Lauf eines Arbeiters.
pub async fn work() -> Result<(), Box<dyn std::error::Error>> {
    let (tell, start) = oneshot::channel();
    let (gone, alone) = oneshot::channel::<()>();
    std::thread::spawn(move || {
        let mut input = io::stdin().lock();
        let mut line = String::new();
        let _ = input.read_line(&mut line);
        let _ = tell.send(line);
        let _ = io::copy(&mut input.by_ref(), &mut io::sink());
        drop(gone);
    });
    // Strg+C und das Ende des Dienstes treffen alle Prozesse zugleich. Wann ein
    // Arbeiter endet, entscheidet allein der Hauptprozess.
    tokio::spawn(async {
        loop {
            crate::shutdown_signal().await;
        }
    });
    let start: Start = serde_json::from_str(&start.await?)
        .map_err(|_| format!("„{ARGUMENT}“ ruft nur das Programm selbst auf."))?;
    let _latch = state::hold(&start.file)?;
    let manager = Manager::new(Arc::new(DiscordConnector { api: start.api }));
    let part = manager::Part {
        number: start.number,
        bots: start.bots,
    };
    manager.restore_part(start.file, part).await?;
    let autosave = manager.clone();
    tokio::spawn(async move { autosave.keep_saving(false).await });
    let process = metrics::MAIN + start.number as i64;
    tokio::spawn(manager.clone().measure(process));
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let port = listener.local_addr()?.port();
    println!("{port}");
    io::stdout().flush()?;
    let app = web::worker(manager.clone(), start.secret);
    tokio::select! {
        done = async { axum::serve(listener, app).await } => done?,
        _ = alone => {}
    }
    manager.stop_all().await;
    manager.save().await;
    manager.save_journals(false).await;
    manager.save_metrics().await;
    Ok(())
}
