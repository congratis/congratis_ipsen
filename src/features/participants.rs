use crate::{services, ApiError, AppState};
use axum::{
    extract::{Extension, State},
    http::StatusCode,
    Json,
};
use christmas_greetings::postgres::store::{AuthSession, ParticipantSummary};

pub(crate) async fn admin_participants(
    State(state): State<AppState>,
    Extension(session): Extension<AuthSession>,
) -> Result<Json<Vec<ParticipantSummary>>, ApiError> {
    if !session.principal.is_admin() {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "Недостаточно прав"));
    }
    let campaign = state
        .store
        .get_campaign(christmas_greetings::postgres::store::LEGACY_CAMPAIGN_ID)
        .await
        .map_err(|error| {
            tracing::error!(?error, "participant campaign phase lookup failed");
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Не удалось загрузить кампанию",
            )
        })?
        .ok_or(ApiError::new(StatusCode::NOT_FOUND, "Кампания не найдена"))?;
    if campaign.phase == "voting" {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "Список участников скрыт во время голосования",
        ));
    }
    let participants = services::admin::list_participants(&state.store)
        .await
        .map_err(|error| {
            tracing::error!(?error, "participant listing failed");
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Не удалось загрузить участников",
            )
        })?;
    Ok(Json(
        participants
            .into_iter()
            .filter(|item| campaign.phase != "writing" || item.submitted)
            .map(|mut item| {
                item.like_count = 0;
                item
            })
            .collect(),
    ))
}

pub(crate) async fn admin_campaign_participants(
    State(state): State<AppState>,
    Extension(session): Extension<AuthSession>,
    axum::extract::Path(campaign_id): axum::extract::Path<String>,
) -> Result<Json<Vec<ParticipantSummary>>, ApiError> {
    if !session.principal.is_admin() {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "Недостаточно прав"));
    }
    let campaign = state
        .store
        .get_campaign(&campaign_id)
        .await
        .map_err(|error| {
            tracing::error!(?error, campaign_id = %campaign_id, "participant campaign phase lookup failed");
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Не удалось загрузить кампанию",
            )
        })?
        .ok_or(ApiError::new(StatusCode::NOT_FOUND, "Кампания не найдена"))?;
    if campaign.phase == "voting" {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "Список участников скрыт во время голосования",
        ));
    }
    let participants = services::admin::list_campaign_participants(&state.store, &campaign_id)
        .await
        .map_err(|error| {
            tracing::error!(?error, campaign_id = %campaign_id, "campaign participants lookup failed");
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Не удалось загрузить участников кампании",
            )
        })?;
    Ok(Json(
        participants
            .into_iter()
            .filter(|item| campaign.phase != "writing" || item.submitted)
            .map(|mut item| {
                item.like_count = 0;
                item
            })
            .collect(),
    ))
}
