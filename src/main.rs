mod app;
mod config;
mod features;
mod services;
mod shared;

use config::Config;

use christmas_greetings::postgres::{outbox::PgOutboxEvent, store::PgStore};
use congratis_api_types::presence::PresenceMsg;
pub(crate) use shared::errors::ApiError;
use std::{
    collections::{HashMap, VecDeque},
    net::{IpAddr, SocketAddr},
    sync::Arc,
    time::Instant,
};
use tokio::sync::{broadcast, Mutex};
use tracing_subscriber::EnvFilter;

#[derive(Clone)]
pub(crate) struct AppState {
    pub(crate) store: PgStore,
    pub(crate) events: broadcast::Sender<PgOutboxEvent>,
    pub(crate) presence_events: broadcast::Sender<PresenceMsg>,
    pub(crate) presence: Arc<Mutex<HashMap<(String, i16), features::runtime::PresenceRecord>>>,
    pub(crate) config: Config,
    pub(crate) admin_login_attempts: Arc<Mutex<HashMap<IpAddr, VecDeque<Instant>>>>,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let config = Config::from_env()?;
    if shared::crypto::link_secret().is_none() {
        tracing::warn!(
            "INVITATION_LINK_SECRET is not set or shorter than 32 characters: \
             invitation links cannot be shown again after issuing"
        );
    }
    let store = PgStore::connect_from_env().await?;
    let app = app::build_router(store, &config).await?;
    let addr: SocketAddr = format!("{}:{}", config.host, config.port).parse()?;
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!("Congratis backend listening on {addr}");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await?;
    Ok(())
}

#[cfg(test)]
mod http_runtime_tests;

#[cfg(test)]
mod session_secret_tests {
    use crate::features::auth::is_valid_secret;

    #[test]
    fn session_and_invitation_secrets_require_64_hex_characters() {
        assert!(is_valid_secret(
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
        ));
        assert!(is_valid_secret(
            "ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789ABCDEF0123456789"
        ));
        assert!(!is_valid_secret("short"));
        assert!(!is_valid_secret(
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdeg"
        ));
        assert!(!is_valid_secret(
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef "
        ));
    }
}
