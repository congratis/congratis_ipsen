use crate::{ApiError, AppState};
use axum::{
    extract::{Extension, State},
    http::StatusCode,
    Json,
};
use christmas_greetings::store::{AuthSession, ParticipantSummary};

pub(crate) async fn admin_participants(
    State(state): State<AppState>,
    Extension(session): Extension<AuthSession>,
) -> Result<Json<Vec<ParticipantSummary>>, ApiError> {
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

pub(crate) async fn admin_campaign_participants(
    State(state): State<AppState>,
    Extension(session): Extension<AuthSession>,
    axum::extract::Path(campaign_id): axum::extract::Path<String>,
) -> Result<Json<Vec<ParticipantSummary>>, ApiError> {
    if session.role != "admin" {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "Недостаточно прав"));
    }
    let participants = state.store.list_campaign_participants(&campaign_id).await.map_err(|error| {
        tracing::error!(?error, campaign_id = %campaign_id, "campaign participants lookup failed");
        ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "Не удалось загрузить участников кампании")
    })?;
    Ok(Json(participants))
}
