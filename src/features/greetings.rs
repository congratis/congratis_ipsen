use crate::features::auth::verify_csrf;
use crate::{services::admin::remove_campaign_avatar_files, ApiError, AppState};
use axum::{
    extract::{Extension, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    Json,
};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use christmas_greetings::postgres::store::{
    AuthSession, ToggleGreetingLikeOutcome, LEGACY_CAMPAIGN_ID,
};
use congratis_api_types::greetings::{
    ActivityFeed, GreetingActivity, GreetingAuthor, GreetingsResponse, PresentationGreeting,
    VotingGreeting, WritingGreeting,
};
use rand::{rngs::OsRng, RngCore};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::env;

/// Stable, session-specific ordering key for anonymous voting cards.
///
/// Both identifiers are UUID strings of fixed length, so concatenating their
/// UTF-8 bytes is unambiguous. SHA-256 provides the same ordering across Rust
/// compiler and standard-library versions.
fn voting_order_key(session_id: &str, greeting_id: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(session_id.as_bytes());
    hasher.update(greeting_id.as_bytes());
    hasher.finalize().into()
}

#[cfg(test)]
mod voting_order_tests {
    use super::voting_order_key;

    #[test]
    fn voting_order_key_is_stable_for_the_same_session_and_greeting() {
        let first = voting_order_key("session-123", "greeting-456");
        let second = voting_order_key("session-123", "greeting-456");
        assert_eq!(first, second);
    }

    #[test]
    fn voting_order_key_is_scoped_to_session_and_greeting() {
        let baseline = voting_order_key("session-123", "greeting-456");
        assert_ne!(baseline, voting_order_key("session-789", "greeting-456"));
        assert_ne!(baseline, voting_order_key("session-123", "greeting-789"));
    }
}

#[derive(Deserialize)]
pub(crate) struct SubmitGreeting {
    surname: String,
    first_name: String,
    message: String,
    #[serde(default)]
    avatar_data_url: Option<String>,
}

pub(crate) async fn list_activity(
    State(state): State<AppState>,
    Extension(session): Extension<AuthSession>,
) -> Result<Json<ActivityFeed>, ApiError> {
    let campaign_id = session.campaign_id.as_deref().unwrap_or(LEGACY_CAMPAIGN_ID);
    let campaign = state
        .store
        .get_campaign(campaign_id)
        .await
        .map_err(|error| {
            tracing::error!(?error, campaign_id = %campaign_id, "activity campaign lookup failed");
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Не удалось загрузить события",
            )
        })?
        .ok_or(ApiError::new(StatusCode::NOT_FOUND, "Кампания не найдена"))?;
    let records = state
        .store
        .list_campaign_activity(campaign_id)
        .await
        .map_err(|error| {
            tracing::error!(?error, campaign_id = %campaign_id, "activity feed lookup failed");
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Не удалось загрузить события",
            )
        })?;
    let items = records
        .into_iter()
        .map(|item| GreetingActivity {
            participant_number: item.slot_number,
            author: GreetingAuthor {
                display_name: format!("{} {}", item.surname, item.first_name),
                surname: item.surname,
                first_name: item.first_name,
                avatar_url: item.avatar_filename.map(|name| format!("/avatars/{name}")),
            },
            submitted_at: item.submitted_at.timestamp(),
        })
        .collect();
    Ok(Json(ActivityFeed {
        submitted_count: usize::try_from(campaign.submitted_count).unwrap_or(usize::MAX),
        items,
    }))
}

pub(crate) async fn list_greetings(
    State(state): State<AppState>,
    Extension(session): Extension<AuthSession>,
) -> Result<Json<GreetingsResponse>, ApiError> {
    let campaign_id = session.campaign_id.as_deref().unwrap_or(LEGACY_CAMPAIGN_ID);
    let campaign = state
        .store
        .get_campaign(campaign_id)
        .await
        .map_err(|error| {
            tracing::error!(?error, campaign_id = %campaign_id, "failed to load campaign phase");
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Не удалось загрузить кампанию",
            )
        })?
        .ok_or(ApiError::new(StatusCode::NOT_FOUND, "Кампания не найдена"))?;
    let phase = campaign.phase;
    let viewer_number = (session.role == "participant")
        .then(|| session.subject_id.parse::<i16>().ok())
        .flatten();
    let mut greetings = state
        .store
        .list_campaign_greetings(campaign_id, viewer_number)
        .await
        .map_err(|error| {
            tracing::error!(?error, "failed to load greetings");
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Не удалось загрузить поздравления",
            )
        })?;

    let response = match phase.as_str() {
        "writing" => {
            // During writing, participants can read only their own submission.
            // Administrators receive no greeting text through this endpoint.
            let items = greetings
                .drain(..)
                .filter(|item| viewer_number == Some(item.slot_number))
                .map(|item| WritingGreeting {
                    id: item.id,
                    ornament_number: item.slot_number,
                    is_mine: true,
                    message: item.message,
                    author: GreetingAuthor {
                        display_name: format!("{} {}", item.surname, item.first_name),
                        surname: item.surname,
                        first_name: item.first_name,
                        avatar_url: item.avatar_filename.map(|name| format!("/avatars/{name}")),
                    },
                })
                .collect();
            GreetingsResponse::Writing { items }
        }
        "voting" => {
            // A session-specific deterministic permutation prevents the public
            // card order and synthetic ordinal from revealing participant slots.
            greetings.sort_by_cached_key(|item| {
                (voting_order_key(&session.id, &item.id), item.id.clone())
            });
            let items = greetings
                .into_iter()
                .enumerate()
                .map(|(index, item)| VotingGreeting {
                    id: item.id,
                    ornament_number: i16::try_from(index + 1).unwrap_or(i16::MAX),
                    message: item.message,
                    liked_by_me: viewer_number.is_some() && item.liked_by_me,
                    is_mine: viewer_number == Some(item.slot_number),
                    can_like: viewer_number.is_some() && viewer_number != Some(item.slot_number),
                })
                .collect();
            GreetingsResponse::Voting { items }
        }
        "presentation" => {
            let items = greetings
                .into_iter()
                .enumerate()
                .map(|(index, item)| PresentationGreeting {
                    id: item.id,
                    ornament_number: i16::try_from(index + 1).unwrap_or(i16::MAX),
                    message: item.message,
                    author: GreetingAuthor {
                        display_name: format!("{} {}", item.surname, item.first_name),
                        surname: item.surname,
                        first_name: item.first_name,
                        avatar_url: item.avatar_filename.map(|name| format!("/avatars/{name}")),
                    },
                    like_count: usize::try_from(item.like_count).unwrap_or(usize::MAX),
                })
                .collect();
            GreetingsResponse::Presentation { items }
        }
        _ => {
            return Err(ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Неизвестная фаза кампании",
            ));
        }
    };
    Ok(Json(response))
}

pub(crate) async fn toggle_greeting_like(
    State(state): State<AppState>,
    headers: HeaderMap,
    Extension(session): Extension<AuthSession>,
    axum::extract::Path(public_id): axum::extract::Path<String>,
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
    let valid_public_id = public_id.len() == 36
        && public_id
            .bytes()
            .enumerate()
            .all(|(index, byte)| match index {
                8 | 13 | 18 | 23 => byte == b'-',
                _ => byte.is_ascii_hexdigit(),
            });
    if !valid_public_id {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Некорректный идентификатор поздравления",
        ));
    }
    let campaign_id = session.campaign_id.as_deref().unwrap_or(LEGACY_CAMPAIGN_ID);
    let target_number = state
        .store
        .greeting_slot_by_public_id(campaign_id, &public_id)
        .await
        .map_err(|error| {
            tracing::error!(?error, campaign_id = %campaign_id, "greeting ID lookup failed");
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Не удалось найти поздравление",
            )
        })?;
    let Some(target_number) = target_number else {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "Поздравление не найдено",
        ));
    };

    if target_number == voter_number {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "Нельзя отметить собственное или неопубликованное поздравление",
        ));
    }

    let outcome = state
        .store
        .toggle_greeting_like(campaign_id, voter_number, target_number)
        .await
        .map_err(|error| {
            tracing::error!(?error, campaign_id = %campaign_id, "greeting like toggle failed");
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Не удалось сохранить отметку «Нравится»",
            )
        })?;
    let liked = match outcome {
        ToggleGreetingLikeOutcome::Updated { liked, .. } => liked,
        ToggleGreetingLikeOutcome::VotingUnavailable => {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "Голосование сейчас недоступно",
            ));
        }
        ToggleGreetingLikeOutcome::LikeLimitReached => {
            return Err(ApiError::new(StatusCode::CONFLICT, "Лимит лайков исчерпан"));
        }
        ToggleGreetingLikeOutcome::GreetingUnavailable => {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "Нельзя отметить собственное или неопубликованное поздравление",
            ));
        }
    };
    Ok(Json(serde_json::json!({"liked": liked})))
}

pub(crate) async fn submit(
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
    let campaign_id = session.campaign_id.as_deref().unwrap_or(LEGACY_CAMPAIGN_ID);
    let claimed = match state
        .store
        .submit_greeting(
            campaign_id,
            ornament,
            surname,
            first_name,
            message,
            avatar_filename.as_deref(),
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
