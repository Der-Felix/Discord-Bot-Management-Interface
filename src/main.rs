use std::{net::Ipv4Addr, sync::Arc};

use bot_manager::{discord::DiscordConnector, manager::Manager, state, web};
use tracing_subscriber::{filter::Targets, layer::SubscriberExt, util::SubscriberInitExt};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Fester Filter statt RUST_LOG: Debug-Spans der Discord-Bibliotheken
    // koennten sonst Tokens in das Log schreiben.
    tracing_subscriber::registry()
        .with(tracing_subscriber::fmt::layer())
        .with(Targets::new().with_target("bot_manager", tracing::Level::INFO))
        .init();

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

    axum::serve(listener, web::router(manager.clone()))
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
