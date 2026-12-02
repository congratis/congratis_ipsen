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
    if session.role != "admin" {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "Недостаточно прав"));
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
    Ok(Json(participants))
}

pub(crate) async fn admin_campaign_participants(
    State(state): State<AppState>,
    Extension(session): Extension<AuthSession>,
    axum::extract::Path(campaign_id): axum::extract::Path<String>,
) -> Result<Json<Vec<ParticipantSummary>>, ApiError> {
    if session.role != "admin" {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "Недостаточно прав"));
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
    Ok(Json(participants))
}
