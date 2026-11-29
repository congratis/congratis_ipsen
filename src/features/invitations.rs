use crate::features::auth::{digest, random_secret, verify_csrf};
use crate::{ApiError, AppState};
use axum::{
    extract::{Extension, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use christmas_greetings::store::AuthSession;
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
pub(crate) struct AddCampaignInvitations {
    count: i16,
}
#[derive(Serialize)]
pub(crate) struct CreatedInvitation {
    ornament_number: i16,
    token: String,
}

pub(crate) async fn admin_reissue_invitation(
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
    let changed =
        crate::services::admin::reissue_invitation(&state.store, None, number, &digest(&token))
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
pub(crate) async fn admin_revoke_invitation(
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
    let changed = crate::services::admin::revoke_invitation(&state.store, None, number)
        .await
        .map_err(|e| {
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

pub(crate) async fn admin_add_campaign_invitations(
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

pub(crate) async fn admin_reissue_campaign_invitation(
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
    let changed = crate::services::admin::reissue_invitation(&state.store, Some(&campaign_id), number, &digest(&token)).await.map_err(|error| {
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

pub(crate) async fn admin_revoke_campaign_invitation(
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
    let changed = crate::services::admin::revoke_invitation(&state.store, Some(&campaign_id), number).await.map_err(|error| {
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
