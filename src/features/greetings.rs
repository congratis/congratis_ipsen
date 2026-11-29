use crate::features::auth::verify_csrf;
use crate::{services::admin::remove_campaign_avatar_files, ApiError, AppState};
use axum::{
    extract::{Extension, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    Json,
};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use christmas_greetings::store::AuthSession;
use congratis_api_types::greetings::Greeting;
use rand::{rngs::OsRng, RngCore};
use serde::Deserialize;
use std::env;

#[derive(Deserialize)]
pub(crate) struct SubmitGreeting {
    surname: String,
    first_name: String,
    message: String,
    #[serde(default)]
    avatar_data_url: Option<String>,
}

pub(crate) async fn list_greetings(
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

pub(crate) async fn toggle_greeting_like(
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
