mod app;
mod config;
mod features;
mod shared;

use config::Config;

use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Extension, State,
    },
    http::{HeaderMap, StatusCode},
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Response,
    },
    Json,
};
use christmas_greetings::store::{AuthSession, GreetingEvent, Store};
use features::auth::random_secret;
use futures::{stream, SinkExt};
use rand::{rngs::OsRng, RngCore};
use serde::Serialize;
use std::{
    collections::HashMap,
    convert::Infallible,
    env,
    net::SocketAddr,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::{broadcast, Mutex};
use tracing_subscriber::EnvFilter;

#[derive(Clone)]
pub(crate) struct AppState {
    pub(crate) store: Store,
    pub(crate) events: broadcast::Sender<GreetingEvent>,
    pub(crate) presence_events: broadcast::Sender<PresenceUpdate>,
    pub(crate) presence: Arc<Mutex<HashMap<(String, i16), PresenceRecord>>>,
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
async fn health(State(state): State<AppState>) -> Result<impl IntoResponse, ApiError> {
    state.store.ping().await.map_err(|e| {
        tracing::error!(?e, "database health check failed");
        ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
    })?;
    Ok((StatusCode::OK, Json(serde_json::json!({"status":"ok"}))))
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

async fn presence_ws(
    State(state): State<AppState>,
    Extension(session): Extension<AuthSession>,
    ws: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    if session.role != "admin" && session.role != "participant" {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "Недостаточно прав"));
    }
    Ok(ws
        .on_upgrade(move |socket| presence_connection(socket, state, session))
        .into_response())
}

async fn sse_events(
    State(state): State<AppState>,
    Extension(session): Extension<AuthSession>,
) -> Result<Sse<impl futures::Stream<Item = Result<Event, Infallible>>>, ApiError> {
    let is_admin = session.role == "admin";
    let campaign_id = session
        .campaign_id
        .unwrap_or_else(|| christmas_greetings::store::LEGACY_CAMPAIGN_ID.to_owned());
    let receiver = state.events.subscribe();
    let stream = stream::unfold(
        (receiver, campaign_id, is_admin),
        |(mut receiver, campaign_id, is_admin)| async move {
            loop {
                let event = match receiver.recv().await {
                    Ok(greeting) if is_admin || greeting.campaign_id == campaign_id => {
                        Event::default()
                            .event("greeting")
                            .json_data(greeting)
                            .unwrap_or_else(|_| Event::default().event("resync").data("snapshot"))
                    }
                    Ok(_) => continue,
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        Event::default().event("resync").data("snapshot")
                    }
                    Err(broadcast::error::RecvError::Closed) => return None,
                };
                return Some((
                    Ok::<Event, Infallible>(event),
                    (receiver, campaign_id, is_admin),
                ));
            }
        },
    );
    Ok(Sse::new(stream).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("keep-alive"),
    ))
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
mod avatar_cleanup_tests {
    use super::{is_managed_avatar_filename, remove_campaign_avatar_files};
    use std::path::Path;

    #[test]
    fn only_generated_png_names_are_managed() {
        assert!(is_managed_avatar_filename(
            "0123456789abcdef0123456789abcdef.png"
        ));
        assert!(!is_managed_avatar_filename("../secret.png"));
        assert!(!is_managed_avatar_filename(
            "0123456789abcdef0123456789abcdef.jpg"
        ));
        assert!(!is_managed_avatar_filename("short.png"));
    }

    #[tokio::test]
    async fn cleanup_is_scoped_safe_and_idempotent() {
        let root = std::env::temp_dir().join(format!(
            "congratis-avatar-cleanup-{}",
            super::random_secret()
        ));
        let avatar_dir = root.join("avatars");
        tokio::fs::create_dir_all(&avatar_dir)
            .await
            .expect("create avatar directory");
        let avatar_name = "0123456789abcdef0123456789abcdef.png";
        let avatar_path = avatar_dir.join(avatar_name);
        let outside_path = root.join("keep.txt");
        tokio::fs::write(&avatar_path, b"avatar")
            .await
            .expect("write avatar");
        tokio::fs::write(&outside_path, b"keep")
            .await
            .expect("write unrelated file");

        let filenames = vec![
            avatar_name.to_owned(),
            "../keep.txt".to_owned(),
            "ffffffffffffffffffffffffffffffff.png".to_owned(),
        ];
        remove_campaign_avatar_files(Path::new(&avatar_dir), &filenames)
            .await
            .expect("remove campaign avatars");
        remove_campaign_avatar_files(Path::new(&avatar_dir), &filenames)
            .await
            .expect("cleanup should be idempotent");

        assert!(!avatar_path.exists(), "managed avatar should be removed");
        assert!(
            outside_path.exists(),
            "path traversal must not remove files outside avatar storage"
        );
        tokio::fs::remove_dir_all(root)
            .await
            .expect("remove test directory");
    }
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
