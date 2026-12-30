use std::{net::Ipv4Addr, sync::Arc};

use bot_manager::{
    auth::{self, Auth},
    discord::DiscordConnector,
    door::{Door, Given},
    fleet::{self, Bots, Fleet},
    journal,
    manager::Manager,
    metrics::Metrics,
    offsite::{self, Offsite},
    release::{self, News},
    state, system,
    uptime::{self, Monitor},
    web,
};
use tracing_subscriber::{filter::Targets, prelude::*};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Fester Filter statt RUST_LOG: Debug-Spans der Discord-Bibliotheken
    // koennten sonst Tokens in das Log schreiben.
    // Ein Arbeiter meldet ueber die Standardausgabe seinen Port.
    let worker = std::env::args().nth(1).as_deref() == Some(fleet::ARGUMENT);
    let output = move || -> Box<dyn std::io::Write> {
        match worker {
            true => Box::new(std::io::stderr()),
            false => Box::new(std::io::stdout()),
        }
    };
    // Farben nur in der Konsole, im Systemprotokoll stören die Steuerzeichen.
    let colors = !worker && std::io::IsTerminal::is_terminal(&std::io::stdout());
    let lines = tracing_subscriber::fmt::layer().with_ansi(colors);
    let (level, unknown) = match std::env::var("DISCORD_BMI_LOG").as_deref() {
        Ok("debug") => (tracing::Level::DEBUG, false),
        Ok("warn") => (tracing::Level::WARN, false),
        Err(_) | Ok("" | "info") => (tracing::Level::INFO, false),
        Ok(_) => (tracing::Level::INFO, true),
    };
    let own = |level| Targets::new().with_target("bot_manager", level);
    tracing_subscriber::registry()
        .with(lines.with_writer(output).with_filter(own(level)))
        // Das Protokoll im Dashboard hängt nicht davon ab, was die Konsole zeigt.
        .with(journal::Collector.with_filter(own(tracing::Level::INFO)))
        .init();
    if unknown {
        tracing::warn!("DISCORD_BMI_LOG kennt nur debug, info und warn, es gilt info");
    }

    let args: Vec<_> = std::env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    match args[..] {
        [] => {}
        [fleet::ARGUMENT] => return fleet::work().await,
        ["passwort-zuruecksetzen"] => return new_password(None),
        ["passwort-zuruecksetzen", name] => return new_password(Some(name)),
        ["wiederherstellen", file] => return restore(file),
        _ => {
            return Err(
                "Aufruf: ohne Angabe, mit passwort-zuruecksetzen [Name] oder mit \
                 wiederherstellen DATEI"
                    .into(),
            )
        }
    }

    let workers = workers()?;
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, web::PORT))
        .await
        .map_err(|e| format!("127.0.0.1:{} ist nicht verfügbar: {e}", web::PORT))?;
    tracing::info!(
        "Discord Bot Management Interface läuft auf http://127.0.0.1:{}",
        web::PORT
    );

    // Erst nach dem Port: So nutzt nie eine zweite Instanz dieselbe Datei.
    if !state::wait_until_free(&state::path()).await? {
        return Err("Prozesse vom letzten Lauf sind noch nicht beendet.".into());
    }
    system::start(state::path());
    let bots = open(workers).await;
    let bots = bots.map_err(|e| format!("{:?} ist nicht lesbar: {e}", state::path()))?;
    let address = |name| std::env::var(name).ok().filter(|url| !url.is_empty());
    let url = address("DISCORD_BMI_URL");
    let mut given = Given {
        address: url.is_some(),
        ..Given::default()
    };
    let access = web::Access::new(Auth::open(&state::path())?, url.as_deref())?;
    let ids = bots.list().await.into_iter().map(|bot| bot.id).collect();
    if access.auth.keep_bots(ids).await.is_err() {
        return Err("Die Rechte der Konten sind nicht lesbar.".into());
    }
    let second = Offsite::new(access.auth.clone(), state::path(), offsite::folder());
    let _ = access.offsite.set(second.clone());
    tokio::spawn(second.run());
    let news = News::new(access.auth.clone(), release::github());
    let _ = access.news.set(news.clone());
    tokio::spawn(news.run());
    match Metrics::open(&state::path()) {
        Ok(metrics) => drop(access.metrics.set(metrics)),
        // Die Bots sind wichtiger als ihre Statistik.
        Err(e) => tracing::warn!("Die Messwerte sind nicht lesbar: {e}"),
    }
    if let Some(url) = url {
        tracing::info!("Von außen erreichbar über {url}");
    }

    let own = "DISCORD_BMI_STATUS_URL";
    let url = address(own).map(|url| web::domain(own, &url)).transpose()?;
    let url = url.map(|domain| format!("https://{domain}"));
    given.status = url.is_some();
    given.files = match ["DISCORD_BMI_TLS_CERT", "DISCORD_BMI_TLS_KEY"].map(address) {
        [Some(cert), Some(key)] => Some((cert.into(), key.into())),
        [None, None] => None,
        _ => return Err("DISCORD_BMI_TLS_CERT und DISCORD_BMI_TLS_KEY gehören zusammen.".into()),
    };
    let monitor = Monitor::open(&state::path(), bots.clone(), uptime::discord(), url)?;
    monitor.mail_through(access.clone());
    tokio::spawn(monitor.clone().run());
    let door = Door::new(&access, monitor.clone(), given);
    let _ = access.door.set(door.clone());
    let page = web::status_page(monitor.clone(), access.clone());
    let app = web::router(bots.clone(), access.clone(), monitor);
    tokio::spawn(web::watch_logins(access.clone(), bots.clone()));
    door.start(app.clone(), page.clone()).await;
    match tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, web::STATUS_PORT)).await {
        Ok(listener) => {
            tokio::spawn(async move { axum::serve(listener, page).await });
            tracing::info!("Statusseite auf http://127.0.0.1:{}", web::STATUS_PORT);
        }
        // Die Bots sind wichtiger als die Seite.
        Err(e) => tracing::warn!(
            "127.0.0.1:{} ist nicht verfügbar, die Statusseite fehlt: {e}",
            web::STATUS_PORT
        ),
    }

    axum::serve(listener, app)
        .with_graceful_shutdown(bot_manager::shutdown_signal())
        .await?;

    tracing::info!("Beende laufende Bots …");
    bots.close().await;
    if let Err(e) = state::settle(&state::path()) {
        tracing::warn!("Die letzten Änderungen liegen noch in der Datei „-wal“: {e}");
    }
    Ok(())
}

/// `None`: Alles laeuft in diesem Prozess.
fn workers() -> Result<Option<usize>, String> {
    let name = "DISCORD_BMI_WORKERS";
    let count = match std::env::var(name) {
        Ok(text) if !text.is_empty() => text.parse().ok(),
        _ => Some(1),
    };
    match count {
        Some(0 | 1) => Ok(None),
        Some(count) if count <= fleet::MAX_WORKERS => Ok(Some(count)),
        _ => Err(format!(
            "{name} muss eine Zahl von 1 bis {} sein.",
            fleet::MAX_WORKERS
        )),
    }
}

async fn open(workers: Option<usize>) -> Result<Bots, state::Error> {
    let Some(count) = workers else {
        let manager = Manager::new(Arc::new(DiscordConnector::default()));
        manager.restore(state::path()).await?;
        tokio::spawn(manager.clone().autosave());
        return Ok(manager.into());
    };
    let fleet = Fleet::start(state::path(), count, std::env::current_exe()?, None).await?;
    let ready = fleet.processes().iter().flatten().count();
    tracing::info!("Die Bots laufen in {ready} von {count} Prozessen");
    Ok(fleet.into())
}

/// Holt eine verschluesselte Sicherung zurueck. Der Schluessel kommt ueber die Eingabe,
/// sonst stuende er im Verlauf der Konsole.
fn restore(file: &str) -> Result<(), Box<dyn std::error::Error>> {
    eprintln!("Gib den Wiederherstellungsschlüssel ein:");
    let mut key = String::new();
    std::io::stdin().read_line(&mut key)?;
    println!("{}", offsite::restore(file.as_ref(), &key)?);
    Ok(())
}

fn new_password(name: Option<&str>) -> Result<(), Box<dyn std::error::Error>> {
    let (name, token) = auth::reset(&state::path(), name).unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(1)
    });
    println!("Das Passwort von {name} ist gelöscht, alle Geräte dieses Kontos sind abgemeldet.");
    println!("Mit diesem Link legst du innerhalb von 24 Stunden ein neues fest:");
    println!("http://127.0.0.1:{}/#reset={token}", web::PORT);
    println!("Über eine eigene Domain geht es auch: Ersetze dafür den Teil vor dem #.");
    Ok(())
}
