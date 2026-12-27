use std::{net::Ipv4Addr, sync::Arc};

use bot_manager::{
    auth::{self, Auth},
    discord::DiscordConnector,
    manager::Manager,
    state, web,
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

    match std::env::args().nth(1).as_deref() {
        None => {}
        Some("passwort-zuruecksetzen") => {
            auth::reset(&state::path())?;
            println!("Das Passwort ist gelöscht, alle Geräte sind abgemeldet.");
            println!(
                "Öffne http://127.0.0.1:{} und lege ein neues fest.",
                web::PORT
            );
            return Ok(());
        }
        Some(_) => return Err("Aufruf: ohne Angabe oder mit passwort-zuruecksetzen".into()),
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
    let url = std::env::var("DISCORD_BMI_URL")
        .ok()
        .filter(|url| !url.is_empty());
    let access = web::Access::new(Auth::open(&state::path())?, url.as_deref())?;
    if let Some(url) = url {
        tracing::info!("Von außen erreichbar über {url}");
    }

    axum::serve(listener, web::router(manager.clone(), access))
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    tracing::info!("Beende laufende Bots …");
    manager.stop_all().await;
    manager.save().await;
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
