mod app;
mod config;
mod features;
mod shared;

use config::Config;

use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use christmas_greetings::store::{GreetingEvent, Store};
use serde::Serialize;
use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::Arc,
};
use tokio::sync::{broadcast, Mutex};
use tracing_subscriber::EnvFilter;

#[derive(Clone)]
pub(crate) struct AppState {
    pub(crate) store: Store,
    pub(crate) events: broadcast::Sender<GreetingEvent>,
    pub(crate) presence_events: broadcast::Sender<features::runtime::PresenceUpdate>,
    pub(crate) presence: Arc<Mutex<HashMap<(String, i16), features::runtime::PresenceRecord>>>,
    pub(crate) cookie_secure: bool,
}

#[derive(Serialize)]
struct ApiMessage {
    message: &'static str,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ApiErrorKind {
    BadRequest,
    Unauthorized,
    Forbidden,
    NotFound,
    Conflict,
    ServiceUnavailable,
    InternalServerError,
    Other(StatusCode),
}

impl ApiErrorKind {
    fn from_status(status: StatusCode) -> Self {
        match status {
            StatusCode::BAD_REQUEST => Self::BadRequest,
            StatusCode::UNAUTHORIZED => Self::Unauthorized,
            StatusCode::FORBIDDEN => Self::Forbidden,
            StatusCode::NOT_FOUND => Self::NotFound,
            StatusCode::CONFLICT => Self::Conflict,
            StatusCode::SERVICE_UNAVAILABLE => Self::ServiceUnavailable,
            StatusCode::INTERNAL_SERVER_ERROR => Self::InternalServerError,
            other => Self::Other(other),
        }
    }

    fn status(self) -> StatusCode {
        match self {
            Self::BadRequest => StatusCode::BAD_REQUEST,
            Self::Unauthorized => StatusCode::UNAUTHORIZED,
            Self::Forbidden => StatusCode::FORBIDDEN,
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::Conflict => StatusCode::CONFLICT,
            Self::ServiceUnavailable => StatusCode::SERVICE_UNAVAILABLE,
            Self::InternalServerError => StatusCode::INTERNAL_SERVER_ERROR,
            Self::Other(status) => status,
        }
    }
}

#[derive(Debug)]
pub(crate) struct ApiError {
    kind: ApiErrorKind,
    message: &'static str,
}

impl ApiError {
    pub(crate) fn new(status: StatusCode, message: &'static str) -> Self {
        Self {
            kind: ApiErrorKind::from_status(status),
            message,
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (
            self.kind.status(),
            Json(ApiMessage {
                message: self.message,
            }),
        )
            .into_response()
    }
}
fn is_managed_avatar_filename(filename: &str) -> bool {
    let Some(stem) = filename.strip_suffix(".png") else {
        return false;
    };
    stem.len() == 32 && stem.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub(crate) async fn remove_campaign_avatar_files(
    directory: &std::path::Path,
    filenames: &[String],
) -> std::io::Result<()> {
    let mut first_error = None;
    for filename in filenames {
        // Avatar names are generated as 128-bit lowercase hex plus ".png".
        // Never trust database values as filesystem paths.
        if !is_managed_avatar_filename(filename) {
            tracing::warn!(filename, "skipping invalid stored avatar filename");
            continue;
        }
        match tokio::fs::remove_file(directory.join(filename)).await {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) if first_error.is_none() => first_error = Some(error),
            Err(_) => {}
        }
    }
    match first_error {
        Some(error) => Err(error),
        None => Ok(()),
    }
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
    let store = Store::connect().await?;
    let app = app::build_router(store, &config).await?;
    let addr: SocketAddr = format!("{}:{}", config.host, config.port).parse()?;
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!("Congratis backend listening on {addr}");
    axum::serve(listener, app).await?;
    Ok(())
}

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

#[cfg(test)]
mod api_error_tests {
    use super::ApiErrorKind;
    use axum::http::StatusCode;

    #[test]
    fn api_error_kinds_preserve_http_status_codes() {
        let cases = [
            (StatusCode::BAD_REQUEST, ApiErrorKind::BadRequest),
            (StatusCode::UNAUTHORIZED, ApiErrorKind::Unauthorized),
            (StatusCode::FORBIDDEN, ApiErrorKind::Forbidden),
            (StatusCode::NOT_FOUND, ApiErrorKind::NotFound),
            (StatusCode::CONFLICT, ApiErrorKind::Conflict),
            (
                StatusCode::SERVICE_UNAVAILABLE,
                ApiErrorKind::ServiceUnavailable,
            ),
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                ApiErrorKind::InternalServerError,
            ),
        ];

        for (status, expected_kind) in cases {
            let kind = ApiErrorKind::from_status(status);
            assert_eq!(kind, expected_kind);
            assert_eq!(kind.status(), status);
        }
    }

    #[test]
    fn api_error_kind_preserves_unclassified_status_codes() {
        let status = StatusCode::TOO_MANY_REQUESTS;
        let kind = ApiErrorKind::from_status(status);

        assert_eq!(kind, ApiErrorKind::Other(status));
        assert_eq!(kind.status(), status);
    }
}
