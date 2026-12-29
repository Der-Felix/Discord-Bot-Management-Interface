#[macro_use]
extern crate say;

pub mod auth;
pub mod configs;
pub mod discord;
pub mod door;
pub mod fleet;
pub mod journal;
pub mod legal;
pub mod mail;
pub mod manager;
pub mod metrics;
pub mod offsite;
mod qr;
pub mod release;
pub mod secret;
pub mod state;
pub mod system;
pub mod tls;
pub mod uptime;
pub mod web;

/// Strg+C oder das Ende des Dienstes.
pub async fn shutdown_signal() {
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
