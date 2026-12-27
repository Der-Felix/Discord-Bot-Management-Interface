use std::{net::Ipv4Addr, sync::Arc};

use bot_manager::{
    auth::{self, Auth},
    discord::DiscordConnector,
    manager::Manager,
    state,
    uptime::{self, Monitor},
    web,
};
use tracing_subscriber::{filter::Targets, layer::SubscriberExt, util::SubscriberInitExt};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Fester Filter statt RUST_LOG: Debug-Spans der Discord-Bibliotheken
    // koennten sonst Tokens in das Log schreiben.
    tracing_subscriber::registry()
        .with(tracing_subscriber::fmt::layer())
        .with(Targets::new().with_target("bot_manager", tracing::Level::INFO))
        .init();

    let args: Vec<_> = std::env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    match args[..] {
        [] => {}
        ["passwort-zuruecksetzen"] => return new_password(None),
        ["passwort-zuruecksetzen", name] => return new_password(Some(name)),
        _ => return Err("Aufruf: ohne Angabe oder mit passwort-zuruecksetzen [Name]".into()),
    }

    let manager = Manager::new(Arc::new(DiscordConnector));
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, web::PORT))
        .await
        .map_err(|e| format!("127.0.0.1:{} ist nicht verfügbar: {e}", web::PORT))?;
    tracing::info!(
        "Discord Bot Management Interface läuft auf http://127.0.0.1:{}",
        web::PORT
    );

    // Erst nach dem Port: So nutzt nie eine zweite Instanz dieselbe Datei.
    let restored = manager.restore(state::path()).await;
    restored.map_err(|e| format!("{:?} ist nicht lesbar: {e}", state::path()))?;
    tokio::spawn(manager.clone().autosave());
    let address = |name| std::env::var(name).ok().filter(|url| !url.is_empty());
    let url = address("DISCORD_BMI_URL");
    let access = web::Access::new(Auth::open(&state::path())?, url.as_deref())?;
    let bots = manager.list().into_iter().map(|bot| bot.id).collect();
    if access.auth.keep_bots(bots).await.is_err() {
        return Err("Die Rechte der Konten sind nicht lesbar.".into());
    }
    if let Some(url) = url {
        tracing::info!("Von außen erreichbar über {url}");
    }

    let own = "DISCORD_BMI_STATUS_URL";
    let url = address(own).map(|url| web::domain(own, &url)).transpose()?;
    let url = url.map(|domain| format!("https://{domain}"));
    let monitor = Monitor::open(&state::path(), manager.clone(), uptime::discord(), url)?;
    tokio::spawn(monitor.clone().run());
    match tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, web::STATUS_PORT)).await {
        Ok(listener) => {
            let page = web::status_page(monitor.clone());
            tokio::spawn(async move { axum::serve(listener, page).await });
            tracing::info!("Statusseite auf http://127.0.0.1:{}", web::STATUS_PORT);
        }
        // Die Bots sind wichtiger als die Seite.
        Err(e) => tracing::warn!(
            "127.0.0.1:{} ist nicht verfügbar, die Statusseite fehlt: {e}",
            web::STATUS_PORT
        ),
    }

    axum::serve(listener, web::router(manager.clone(), access, monitor))
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    tracing::info!("Beende laufende Bots …");
    manager.stop_all().await;
    manager.save().await;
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

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        match signal(SignalKind::terminate()) {
            Ok(mut term) => tokio::select! {
                _ = ctrl_c => {}
                _ = term.recv() => {}
            },
            Err(_) => ctrl_c.await,
        }
    }
    #[cfg(not(unix))]
    ctrl_c.await;
}
