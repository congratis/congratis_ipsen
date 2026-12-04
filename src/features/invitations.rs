use crate::features::auth::verify_csrf;
use crate::{ApiError, AppState};
use axum::{
    extract::{Extension, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use christmas_greetings::postgres::store::{AuthSession, LEGACY_CAMPAIGN_ID};
use serde::Deserialize;

#[derive(Deserialize)]
pub(crate) struct AddCampaignInvitations {
    count: i16,
}

pub(crate) async fn admin_reissue_invitation(
    State(state): State<AppState>,
    headers: HeaderMap,
    Extension(session): Extension<AuthSession>,
    axum::extract::Path(number): axum::extract::Path<i16>,
) -> Result<Json<serde_json::Value>, ApiError> {
    if !session.principal.is_admin() {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "Недостаточно прав"));
    }
    verify_csrf(&headers, &session)?;
    if !(1..=35).contains(&number) {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Некорректный номер шара",
        ));
    }
    let token =
        crate::services::admin::reissue_invitation(&state.store, LEGACY_CAMPAIGN_ID, number)
            .await
            .map_err(|error| {
                tracing::error!(?error, "invitation reissue failed");
                ApiError::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Не удалось перевыпустить приглашение",
                )
            })?
            .ok_or_else(|| {
                ApiError::new(
                    StatusCode::CONFLICT,
                    "Приглашение уже активировано, использовано или номер не существует",
                )
            })?;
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
    if !session.principal.is_admin() {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "Недостаточно прав"));
    }
    verify_csrf(&headers, &session)?;
    if !(1..=35).contains(&number) {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Некорректный номер шара",
        ));
    }
    let changed =
        crate::services::admin::revoke_invitation(&state.store, LEGACY_CAMPAIGN_ID, number)
            .await
            .map_err(|error| {
                tracing::error!(?error, "invitation revoke failed");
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
) -> Result<
    (
        StatusCode,
        Json<Vec<crate::services::admin::CreatedInvitation>>,
    ),
    ApiError,
> {
    if !session.principal.is_admin() {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "Недостаточно прав"));
    }
    verify_csrf(&headers, &session)?;
    if !(1..=35).contains(&payload.count) {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Количество приглашений должно быть от 1 до 35",
        ));
    }
    let invitations = crate::services::admin::add_campaign_invitations(
        &state.store,
        &campaign_id,
        payload.count,
    )
    .await
    .map_err(|error| match error {
        crate::services::admin::AddCampaignInvitationsError::Lookup(error) => {
            tracing::error!(?error, campaign_id = %campaign_id, "campaign invitation lookup failed");
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Не удалось загрузить приглашения кампании",
            )
        }
        crate::services::admin::AddCampaignInvitationsError::InvalidCount => ApiError::new(
            StatusCode::BAD_REQUEST,
            "Количество приглашений должно быть от 1 до 35",
        ),
        crate::services::admin::AddCampaignInvitationsError::InsufficientSlots => ApiError::new(
            StatusCode::CONFLICT,
            "В кампании недостаточно свободных номеров шаров",
        ),
        crate::services::admin::AddCampaignInvitationsError::Insert(error) => {
            tracing::error!(?error, campaign_id = %campaign_id, "adding campaign invitations failed");
            ApiError::new(
                StatusCode::CONFLICT,
                "Не удалось добавить приглашения; проверьте занятые номера и повторите попытку",
            )
        }
    })?;
    Ok((StatusCode::CREATED, Json(invitations)))
}

pub(crate) async fn admin_reissue_campaign_invitation(
    State(state): State<AppState>,
    headers: HeaderMap,
    Extension(session): Extension<AuthSession>,
    axum::extract::Path((campaign_id, number)): axum::extract::Path<(String, i16)>,
) -> Result<Json<serde_json::Value>, ApiError> {
    if !session.principal.is_admin() {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "Недостаточно прав"));
    }
    verify_csrf(&headers, &session)?;
    if !(1..=35).contains(&number) {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Некорректный номер шара",
        ));
    }
    let token = crate::services::admin::reissue_invitation(
        &state.store,
        &campaign_id,
        number,
    )
    .await
    .map_err(|error| {
        tracing::error!(?error, campaign_id = %campaign_id, number, "campaign invitation reissue failed");
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Не удалось перевыпустить приглашение",
        )
    })?
    .ok_or_else(|| {
        ApiError::new(
            StatusCode::CONFLICT,
            "Приглашение уже активировано, использовано или не существует",
        )
    })?;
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
    if !session.principal.is_admin() {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "Недостаточно прав"));
    }
    verify_csrf(&headers, &session)?;
    if !(1..=35).contains(&number) {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Некорректный номер шара",
        ));
    }
    let changed = crate::services::admin::revoke_invitation(
        &state.store,
        &campaign_id,
        number,
    )
    .await
    .map_err(|error| {
        tracing::error!(?error, campaign_id = %campaign_id, number, "campaign invitation revoke failed");
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Не удалось отозвать приглашение",
        )
    })?;
    if !changed {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "Приглашение уже активировано, использовано или не существует",
        ));
    }
    Ok(StatusCode::NO_CONTENT)
}
