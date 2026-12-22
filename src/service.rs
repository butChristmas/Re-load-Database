use std::io;
use std::net::SocketAddr;

mod http;

use crate::security::AccountStore;
use http::{router, router_with_security};

pub use http::ApiToken;

/// Serves the beta HTTP API on a loopback address only.
pub async fn serve(
    database: crate::Database,
    token: ApiToken,
    address: SocketAddr,
) -> io::Result<()> {
    if !address.ip().is_loopback() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "database API may only bind to a loopback address",
        ));
    }

    let listener = tokio::net::TcpListener::bind(address).await?;
    eprintln!(
        "Re-load • Database beta API listening on {}",
        listener.local_addr()?
    );
    axum::serve(listener, router(database, token))
        .with_graceful_shutdown(async {
            if let Err(error) = tokio::signal::ctrl_c().await {
                eprintln!("failed to listen for shutdown signal: {error}");
            }
        })
        .await
        .map_err(io::Error::other)
}

pub async fn serve_with_security(
    database: crate::Database,
    token: ApiToken,
    address: SocketAddr,
    accounts: AccountStore,
) -> io::Result<()> {
    if !address.ip().is_loopback() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "database API may only bind to a loopback address",
        ));
    }

    let listener = tokio::net::TcpListener::bind(address).await?;
    eprintln!(
        "Re-load • Database beta API listening on {}",
        listener.local_addr()?
    );
    axum::serve(listener, router_with_security(database, token, accounts))
        .with_graceful_shutdown(async {
            if let Err(error) = tokio::signal::ctrl_c().await {
                eprintln!("failed to listen for shutdown signal: {error}");
            }
        })
        .await
        .map_err(io::Error::other)
}

#[cfg(test)]
#[path = "service_tests.rs"]
mod tests;
