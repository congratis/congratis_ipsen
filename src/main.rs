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
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use christmas_greetings::store::{AuthSession, GreetingEvent, Store};
use congratis_api_types::greetings::Greeting;
use features::auth::{digest, random_secret, verify_csrf};
use futures::{stream, SinkExt};
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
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
struct AppState {
    store: Store,
    events: broadcast::Sender<GreetingEvent>,
    presence_events: broadcast::Sender<PresenceUpdate>,
    presence: Arc<Mutex<HashMap<(String, i16), PresenceRecord>>>,
    cookie_secure: bool,
}

#[derive(Serialize)]
struct LeaderboardEntry {
    display_name: String,
    avatar_url: Option<String>,
    like_count: usize,
}
#[derive(Deserialize)]
struct AddCampaignInvitations {
    count: i16,
}
#[derive(Serialize)]
struct CreatedInvitation {
    ornament_number: i16,
    token: String,
}
#[derive(Deserialize)]
struct SubmitGreeting {
    surname: String,
    first_name: String,
    message: String,
    #[serde(default)]
    avatar_data_url: Option<String>,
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
struct ApiError {
    kind: ApiErrorKind,
    message: &'static str,
}

impl ApiError {
    fn new(status: StatusCode, message: &'static str) -> Self {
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
async fn list_greetings(
    State(state): State<AppState>,
    Extension(session): Extension<AuthSession>,
) -> Result<Json<Vec<Greeting>>, ApiError> {
    let campaign_id = session
        .campaign_id
        .as_deref()
        .unwrap_or(christmas_greetings::store::LEGACY_CAMPAIGN_ID);
    let ornaments = state
        .store
        .list_campaign_greetings(campaign_id)
        .await
        .map_err(|e| {
            tracing::error!(?e, "failed to load greetings");
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Не удалось загрузить поздравления",
            )
        })?;
    Ok(Json(
        ornaments
            .into_iter()
            .filter_map(|o| {
                Some(Greeting {
                    ornament_number: o.ornament_number,
                    display_name: o.display_name?,
                    surname: o.surname.unwrap_or_default(),
                    first_name: o.first_name.unwrap_or_default(),
                    avatar_url: o.avatar_filename.map(|name| format!("/avatars/{name}")),
                    message: o.message?,
                    like_count: o.liked_by.len(),
                    liked_by_me: session.role == "participant"
                        && session
                            .subject_id
                            .parse::<i16>()
                            .ok()
                            .is_some_and(|number| o.liked_by.contains(&number)),
                })
            })
            .collect(),
    ))
}

async fn toggle_greeting_like(
    State(state): State<AppState>,
    headers: HeaderMap,
    Extension(session): Extension<AuthSession>,
    axum::extract::Path(target_number): axum::extract::Path<i16>,
) -> Result<Json<serde_json::Value>, ApiError> {
    if session.role != "participant" {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "Только участник может ставить лайки",
        ));
    }
    verify_csrf(&headers, &session)?;
    let voter_number = session.subject_id.parse::<i16>().map_err(|_| {
        ApiError::new(
            StatusCode::FORBIDDEN,
            "Некорректная учётная запись участника",
        )
    })?;
    if !(1..=35).contains(&target_number) {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Некорректный номер поздравления",
        ));
    }
    let campaign_id = session
        .campaign_id
        .as_deref()
        .unwrap_or(christmas_greetings::store::LEGACY_CAMPAIGN_ID);
    let Some((liked, like_count)) = state.store.toggle_greeting_like(campaign_id, voter_number, target_number).await.map_err(|error| {
        tracing::error!(?error, campaign_id = %campaign_id, target_number, "greeting like toggle failed");
        ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "Не удалось сохранить отметку «Нравится»")
    })? else {
        return Err(ApiError::new(StatusCode::CONFLICT, "Нельзя отметить собственное или неопубликованное поздравление"));
    };
    Ok(Json(
        serde_json::json!({"liked": liked, "like_count": like_count}),
    ))
}

async fn leaderboard(
    State(state): State<AppState>,
    Extension(session): Extension<AuthSession>,
) -> Result<Json<Vec<LeaderboardEntry>>, ApiError> {
    let campaign_id = session
        .campaign_id
        .as_deref()
        .unwrap_or(christmas_greetings::store::LEGACY_CAMPAIGN_ID);
    let mut entries: Vec<LeaderboardEntry> = state
        .store
        .list_campaign_greetings(campaign_id)
        .await
        .map_err(|error| {
            tracing::error!(?error, "leaderboard lookup failed");
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Не удалось загрузить рейтинг поздравлений",
            )
        })?
        .into_iter()
        .filter_map(|item| {
            Some(LeaderboardEntry {
                display_name: item.display_name?,
                avatar_url: item.avatar_filename.map(|name| format!("/avatars/{name}")),
                like_count: item.liked_by.len(),
            })
        })
        .collect();
    entries.sort_by(|a, b| {
        b.like_count
            .cmp(&a.like_count)
            .then_with(|| a.display_name.cmp(&b.display_name))
    });
    entries.truncate(5);
    Ok(Json(entries))
}

async fn submit(
    State(state): State<AppState>,
    headers: HeaderMap,
    Extension(session): Extension<AuthSession>,
    Json(payload): Json<SubmitGreeting>,
) -> Result<impl IntoResponse, ApiError> {
    if session.role != "participant" {
        return Err(ApiError::new(
            StatusCode::FORBIDDEN,
            "Только участник может отправить поздравление",
        ));
    }
    verify_csrf(&headers, &session)?;
    let ornament: i16 = session.subject_id.parse().map_err(|_| {
        ApiError::new(
            StatusCode::FORBIDDEN,
            "Некорректная учётная запись участника",
        )
    })?;
    let surname = payload.surname.trim();
    let first_name = payload.first_name.trim();
    let message = payload.message.trim();
    if surname.is_empty()
        || surname.chars().count() > 80
        || first_name.is_empty()
        || first_name.chars().count() > 80
    {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Фамилия и имя обязательны (до 80 символов каждое)",
        ));
    }
    if message.is_empty() || message.chars().count() > 500 {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Поздравление должно содержать от 1 до 500 символов",
        ));
    }
    let mut avatar_filename: Option<String> = None;
    if let Some(data_url) = payload.avatar_data_url.as_deref() {
        let (declared_type, encoded) = data_url.split_once(",").ok_or(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Некорректный формат фотографии",
        ))?;
        if !matches!(
            declared_type,
            "data:image/jpeg;base64" | "data:image/png;base64" | "data:image/webp;base64"
        ) {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "Поддерживаются только JPEG, PNG и WebP",
            ));
        }
        let bytes = BASE64.decode(encoded).map_err(|_| {
            ApiError::new(StatusCode::BAD_REQUEST, "Некорректные данные фотографии")
        })?;
        if bytes.is_empty() || bytes.len() > 1024 * 1024 {
            return Err(ApiError::new(
                StatusCode::PAYLOAD_TOO_LARGE,
                "Фотография должна быть не больше 1 МБ",
            ));
        }
        let format = image::guess_format(&bytes).map_err(|_| {
            ApiError::new(
                StatusCode::BAD_REQUEST,
                "Файл не является корректным изображением",
            )
        })?;
        let expected = match declared_type {
            "data:image/jpeg;base64" => image::ImageFormat::Jpeg,
            "data:image/png;base64" => image::ImageFormat::Png,
            _ => image::ImageFormat::WebP,
        };
        if format != expected {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "Тип файла не совпадает с содержимым",
            ));
        }
        let (width, height) = image::ImageReader::with_format(std::io::Cursor::new(&bytes), format)
            .into_dimensions()
            .map_err(|_| {
                ApiError::new(StatusCode::BAD_REQUEST, "Не удалось прочитать изображение")
            })?;
        if width == 0
            || height == 0
            || width > 10_000
            || height > 10_000
            || (width as u64) * (height as u64) > 40_000_000
        {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "Слишком большое разрешение фотографии",
            ));
        }
        let decoded = image::load_from_memory_with_format(&bytes, format).map_err(|_| {
            ApiError::new(StatusCode::BAD_REQUEST, "Не удалось прочитать изображение")
        })?;
        let normalized = decoded.thumbnail(512, 512);
        let mut output = std::io::Cursor::new(Vec::new());
        normalized
            .write_to(&mut output, image::ImageFormat::Png)
            .map_err(|_| {
                ApiError::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Не удалось обработать фотографию",
                )
            })?;
        let mut random = [0u8; 16];
        OsRng.fill_bytes(&mut random);
        let filename = format!("{}.png", hex::encode(random));
        let directory = env::var("AVATAR_DIR").unwrap_or_else(|_| "/data/avatars".to_owned());
        tokio::fs::create_dir_all(&directory).await.map_err(|_| {
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Хранилище фотографий недоступно",
            )
        })?;
        let path = std::path::Path::new(&directory).join(&filename);
        tokio::fs::write(&path, output.into_inner())
            .await
            .map_err(|_| {
                ApiError::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Не удалось сохранить фотографию",
                )
            })?;
        avatar_filename = Some(filename);
    }
    let campaign_id = session
        .campaign_id
        .as_deref()
        .unwrap_or(christmas_greetings::store::LEGACY_CAMPAIGN_ID);
    let claimed = match state
        .store
        .claim_greeting(
            campaign_id,
            ornament,
            surname,
            first_name,
            avatar_filename.as_deref(),
            message,
        )
        .await
    {
        Ok(claimed) => claimed,
        Err(error) => {
            tracing::error!(?error, "greeting claim failed");
            if let Some(filename) = avatar_filename.as_deref() {
                let directory =
                    env::var("AVATAR_DIR").unwrap_or_else(|_| "/data/avatars".to_owned());
                if let Err(cleanup_error) = remove_campaign_avatar_files(
                    std::path::Path::new(&directory),
                    &[filename.to_owned()],
                )
                .await
                {
                    tracing::warn!(
                        ?cleanup_error,
                        filename,
                        "failed to clean up unclaimed avatar"
                    );
                }
            }
            return Err(ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Ошибка базы данных",
            ));
        }
    };
    if !claimed {
        if let Some(filename) = avatar_filename.as_deref() {
            let directory = env::var("AVATAR_DIR").unwrap_or_else(|_| "/data/avatars".to_owned());
            if let Err(error) = remove_campaign_avatar_files(
                std::path::Path::new(&directory),
                &[filename.to_owned()],
            )
            .await
            {
                tracing::warn!(?error, filename, "failed to clean up unclaimed avatar");
            }
        }
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "Поздравление уже отправлено",
        ));
    }
    Ok((
        StatusCode::CREATED,
        Json(serde_json::json!({
            "message":"Поздравление сохранено", "ornament_number":ornament
        })),
    ))
}
async fn admin_participants(
    State(state): State<AppState>,
    Extension(session): Extension<AuthSession>,
) -> Result<Json<Vec<christmas_greetings::store::ParticipantSummary>>, ApiError> {
    if session.role != "admin" {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "Недостаточно прав"));
    }
    let participants = state.store.list_participants().await.map_err(|e| {
        tracing::error!(?e, "participant listing failed");
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Не удалось загрузить участников",
        )
    })?;
    Ok(Json(participants))
}
async fn admin_reissue_invitation(
    State(state): State<AppState>,
    headers: HeaderMap,
    Extension(session): Extension<AuthSession>,
    axum::extract::Path(number): axum::extract::Path<i16>,
) -> Result<Json<serde_json::Value>, ApiError> {
    if session.role != "admin" {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "Недостаточно прав"));
    }
    verify_csrf(&headers, &session)?;
    if !(1..=35).contains(&number) {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Некорректный номер шара",
        ));
    }
    let token = random_secret();
    let changed = state
        .store
        .reissue_invitation(number, &digest(&token))
        .await
        .map_err(|e| {
            tracing::error!(?e, "invitation reissue failed");
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Не удалось перевыпустить приглашение",
            )
        })?;
    if !changed {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "Приглашение уже активировано, использовано или номер не существует",
        ));
    }
    Ok(Json(
        serde_json::json!({"ornament_number":number,"token":token}),
    ))
}
async fn admin_revoke_invitation(
    State(state): State<AppState>,
    headers: HeaderMap,
    Extension(session): Extension<AuthSession>,
    axum::extract::Path(number): axum::extract::Path<i16>,
) -> Result<StatusCode, ApiError> {
    if session.role != "admin" {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "Недостаточно прав"));
    }
    verify_csrf(&headers, &session)?;
    if !(1..=35).contains(&number) {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Некорректный номер шара",
        ));
    }
    let changed = state.store.revoke_invitation(number).await.map_err(|e| {
        tracing::error!(?e, "invitation revoke failed");
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Не удалось отозвать приглашение",
        )
    })?;
    if !changed {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "Приглашение уже активировано, использовано или номер не существует",
        ));
    }
    Ok(StatusCode::NO_CONTENT)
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

async fn admin_campaign_participants(
    State(state): State<AppState>,
    Extension(session): Extension<AuthSession>,
    axum::extract::Path(campaign_id): axum::extract::Path<String>,
) -> Result<Json<Vec<christmas_greetings::store::ParticipantSummary>>, ApiError> {
    if session.role != "admin" {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "Недостаточно прав"));
    }
    let participants = state.store.list_campaign_participants(&campaign_id).await.map_err(|error| {
        tracing::error!(?error, campaign_id = %campaign_id, "campaign participants lookup failed");
        ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "Не удалось загрузить участников кампании")
    })?;
    Ok(Json(participants))
}

async fn admin_add_campaign_invitations(
    State(state): State<AppState>,
    headers: HeaderMap,
    Extension(session): Extension<AuthSession>,
    axum::extract::Path(campaign_id): axum::extract::Path<String>,
    Json(payload): Json<AddCampaignInvitations>,
) -> Result<(StatusCode, Json<Vec<CreatedInvitation>>), ApiError> {
    if session.role != "admin" {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "Недостаточно прав"));
    }
    verify_csrf(&headers, &session)?;
    let count = payload.count;
    if !(1..=35).contains(&count) {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Количество приглашений должно быть от 1 до 35",
        ));
    }
    let existing = state.store.list_campaign_ornaments(&campaign_id).await.map_err(|error| {
        tracing::error!(?error, campaign_id = %campaign_id, "campaign invitation lookup failed");
        ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "Не удалось загрузить приглашения кампании")
    })?;
    let occupied: std::collections::HashSet<i16> =
        existing.iter().map(|item| item.ornament_number).collect();
    let available: Vec<i16> = (1..=35)
        .filter(|number| !occupied.contains(number))
        .take(count as usize)
        .collect();
    if available.len() != count as usize {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "В кампании недостаточно свободных номеров шаров",
        ));
    }
    let mut hashes = Vec::with_capacity(available.len());
    let mut invitations = Vec::with_capacity(available.len());
    for number in available {
        let token = random_secret();
        hashes.push((number, digest(&token)));
        invitations.push(CreatedInvitation {
            ornament_number: number,
            token,
        });
    }
    state.store.insert_campaign_invitations(&campaign_id, &hashes).await.map_err(|error| {
        tracing::error!(?error, campaign_id = %campaign_id, "adding campaign invitations failed");
        ApiError::new(StatusCode::CONFLICT, "Не удалось добавить приглашения; проверьте занятые номера и повторите попытку")
    })?;
    Ok((StatusCode::CREATED, Json(invitations)))
}

async fn admin_reissue_campaign_invitation(
    State(state): State<AppState>,
    headers: HeaderMap,
    Extension(session): Extension<AuthSession>,
    axum::extract::Path((campaign_id, number)): axum::extract::Path<(String, i16)>,
) -> Result<Json<serde_json::Value>, ApiError> {
    if session.role != "admin" {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "Недостаточно прав"));
    }
    verify_csrf(&headers, &session)?;
    if !(1..=35).contains(&number) {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Некорректный номер шара",
        ));
    }
    let token = random_secret();
    let changed = state.store.reissue_campaign_invitation(&campaign_id, number, &digest(&token)).await.map_err(|error| {
        tracing::error!(?error, campaign_id = %campaign_id, number, "campaign invitation reissue failed");
        ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "Не удалось перевыпустить приглашение")
    })?;
    if !changed {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "Приглашение уже активировано, использовано или не существует",
        ));
    }
    Ok(Json(
        serde_json::json!({"ornament_number":number,"token":token}),
    ))
}

async fn admin_revoke_campaign_invitation(
    State(state): State<AppState>,
    headers: HeaderMap,
    Extension(session): Extension<AuthSession>,
    axum::extract::Path((campaign_id, number)): axum::extract::Path<(String, i16)>,
) -> Result<StatusCode, ApiError> {
    if session.role != "admin" {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "Недостаточно прав"));
    }
    verify_csrf(&headers, &session)?;
    if !(1..=35).contains(&number) {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Некорректный номер шара",
        ));
    }
    let changed = state.store.revoke_campaign_invitation(&campaign_id, number).await.map_err(|error| {
        tracing::error!(?error, campaign_id = %campaign_id, number, "campaign invitation revoke failed");
        ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "Не удалось отозвать приглашение")
    })?;
    if !changed {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "Приглашение уже активировано, использовано или не существует",
        ));
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Clone)]
struct PresenceRecord {
    connections: usize,
    last_activity: i64,
    filling: bool,
}

#[derive(Debug, Clone, Serialize)]
struct PresenceUpdate {
    kind: String,
    campaign_id: String,
    ornament_number: i16,
    online: bool,
    filling: bool,
    online_count: usize,
}

fn presence_message(update: &PresenceUpdate) -> Result<Message, serde_json::Error> {
    Ok(Message::Text(serde_json::to_string(update)?.into()))
}

async fn publish_presence(state: &AppState, campaign_id: &str, ornament_number: i16) {
    let now = chrono::Utc::now().timestamp();
    let presence = state.presence.lock().await;
    let online_count = presence
        .iter()
        .filter(|((campaign, _), record)| campaign == campaign_id && record.connections > 0)
        .count();
    let record = presence.get(&(campaign_id.to_owned(), ornament_number));
    let online = record.is_some_and(|item| item.connections > 0);
    let filling =
        record.is_some_and(|item| online && item.filling && now - item.last_activity <= 30);
    drop(presence);
    let _ = state.presence_events.send(PresenceUpdate {
        kind: "presence".into(),
        campaign_id: campaign_id.to_owned(),
        ornament_number,
        online,
        filling,
        online_count,
    });
}

async fn presence_connection(mut socket: WebSocket, state: AppState, session: AuthSession) {
    let is_admin = session.role == "admin";
    let campaign_id = session
        .campaign_id
        .clone()
        .unwrap_or_else(|| christmas_greetings::store::LEGACY_CAMPAIGN_ID.to_owned());
    let ornament_number = if is_admin {
        None
    } else {
        session.subject_id.parse::<i16>().ok()
    };
    let mut receiver = state.presence_events.subscribe();

    if let Some(number) = ornament_number {
        {
            let mut presence = state.presence.lock().await;
            let record = presence
                .entry((campaign_id.clone(), number))
                .or_insert(PresenceRecord {
                    connections: 0,
                    last_activity: 0,
                    filling: false,
                });
            record.connections += 1;
        }
        publish_presence(&state, &campaign_id, number).await;
    } else if is_admin {
        let snapshot = state.presence.lock().await.clone();
        for ((campaign, number), record) in snapshot {
            let now = chrono::Utc::now().timestamp();
            let online_count = state
                .presence
                .lock()
                .await
                .iter()
                .filter(|((id, _), value)| id == &campaign && value.connections > 0)
                .count();
            let update = PresenceUpdate {
                kind: "presence".into(),
                campaign_id: campaign,
                ornament_number: number,
                online: record.connections > 0,
                filling: record.connections > 0
                    && record.filling
                    && now - record.last_activity <= 30,
                online_count,
            };
            if let Ok(message) = presence_message(&update) {
                if socket.send(message).await.is_err() {
                    return;
                }
            }
        }
    } else {
        let _ = socket.close().await;
        return;
    }

    let mut ping_interval = tokio::time::interval(Duration::from_secs(20));
    let mut last_pong = Instant::now();
    loop {
        tokio::select! {
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Text(text))) if !is_admin => {
                        if let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) {
                            if value.get("type").and_then(|v| v.as_str()) == Some("activity") {
                                if let Some(number) = ornament_number {
                                    if let Some(record) = state.presence.lock().await.get_mut(&(campaign_id.clone(), number)) {
                                        record.last_activity = chrono::Utc::now().timestamp();
                                        record.filling = true;
                                    }
                                    publish_presence(&state, &campaign_id, number).await;
                                }
                            }
                        }
                    }
                    Some(Ok(Message::Pong(_))) => last_pong = Instant::now(),
                    Some(Ok(Message::Ping(payload))) => {
                        if socket.send(Message::Pong(payload)).await.is_err() { break; }
                    }
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                    _ => {}
                }
            }
            event = receiver.recv() => {
                if let Ok(update) = event {
                    if is_admin || update.campaign_id == campaign_id {
                        let outgoing = if is_admin {
                            presence_message(&update)
                        } else {
                            Ok(Message::Text(serde_json::json!({
                                "kind": "count",
                                "online_count": update.online_count
                            }).to_string().into()))
                        };
                        if let Ok(message) = outgoing {
                            if socket.send(message).await.is_err() { break; }
                        }
                    }
                }
            }
            _ = ping_interval.tick() => {
                if last_pong.elapsed() > Duration::from_secs(45) { break; }
                if socket.send(Message::Ping(Vec::new().into())).await.is_err() { break; }
                if let Some(number) = ornament_number {
                    let now = chrono::Utc::now().timestamp();
                    let expired = {
                        let mut presence = state.presence.lock().await;
                        if let Some(record) = presence.get_mut(&(campaign_id.clone(), number)) {
                            if record.filling && now - record.last_activity > 30 {
                                record.filling = false;
                                true
                            } else { false }
                        } else { false }
                    };
                    if expired { publish_presence(&state, &campaign_id, number).await; }
                }
            }
        }
    }

    if let Some(number) = ornament_number {
        let mut presence = state.presence.lock().await;
        let key = (campaign_id.clone(), number);
        if let Some(record) = presence.get_mut(&key) {
            record.connections = record.connections.saturating_sub(1);
            if record.connections == 0 {
                presence.remove(&key);
            }
        }
        drop(presence);
        publish_presence(&state, &campaign_id, number).await;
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
