use crate::features::auth::verify_csrf;
use crate::{ApiError, AppState};
use axum::{
    extract::{Extension, Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use christmas_greetings::postgres::store::{AdvanceCampaignPhaseOutcome, AuthSession};
use congratis_domain::PhaseAdvanceError;
use congratis_api_types::campaigns::{
    AdvanceCampaignPhaseRequest, AdvanceCampaignPhaseResponse, CampaignAdminItem, CampaignPhase,
    CampaignSummary,
};
use congratis_domain::validate_campaign_size;
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
pub(crate) struct CreateCampaign {
    participant_count: i16,
}
#[derive(Deserialize)]
pub(crate) struct CreateNamedCampaign {
    name: String,
    participant_count: i16,
}
#[derive(Deserialize)]
pub(crate) struct DeleteCampaign {
    confirm_name: String,
}
#[derive(Serialize)]
pub(crate) struct CreateCampaignResponse {
    campaign: CampaignAdminItem,
    invitations: Vec<CreatedInvitation>,
}

pub(crate) type CreatedInvitation = crate::services::admin::CreatedInvitation;

fn campaign_numbers(count: i16) -> Result<Vec<i16>, ApiError> {
    if validate_campaign_size(count).is_err() {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Количество участников должно быть от 1 до 35",
        ));
    }
    Ok((1..=count).collect())
}

pub(crate) async fn campaign_summary(
    State(state): State<AppState>,
    Extension(session): Extension<AuthSession>,
) -> Result<Json<CampaignSummary>, ApiError> {
    let campaign_id = session
        .principal
        .participant_campaign_id()
        .ok_or(ApiError::new(
            StatusCode::FORBIDDEN,
            "Для этой сессии кампания не назначена",
        ))?;
    let summary = crate::services::admin::campaign_summary(&state.store, campaign_id)
        .await
        .map_err(|error| {
            tracing::error!(?error, campaign_id = %campaign_id, "campaign summary lookup failed");
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Не удалось загрузить состояние кампании",
            )
        })?;
    Ok(Json(CampaignSummary {
        phase: summary.phase,
        participant_count: summary.participant_count,
        submitted_count: summary.submitted_count,
        campaign_name: summary.campaign_name,
    }))
}
pub(crate) async fn admin_create_campaign(
    State(state): State<AppState>,
    headers: HeaderMap,
    Extension(session): Extension<AuthSession>,
    Json(payload): Json<CreateCampaign>,
) -> Result<(StatusCode, Json<Vec<CreatedInvitation>>), ApiError> {
    if !session.principal.is_admin() {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "Недостаточно прав"));
    }
    verify_csrf(&headers, &session)?;

    let _numbers = campaign_numbers(payload.participant_count)?;
    let created =
        crate::services::admin::create_legacy_campaign(&state.store, payload.participant_count)
            .await
            .map_err(|error| {
                if error.to_string().contains("not empty") {
                    ApiError::new(
                        StatusCode::CONFLICT,
                        "Кампания уже создана; изменить занятые слоты нельзя",
                    )
                } else {
                    tracing::error!(?error, "campaign creation failed");
                    ApiError::new(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Не удалось создать кампанию",
                    )
                }
            })?;
    Ok((StatusCode::CREATED, Json(created)))
}

pub(crate) async fn admin_list_campaigns(
    State(state): State<AppState>,
    Extension(session): Extension<AuthSession>,
) -> Result<Json<Vec<CampaignAdminItem>>, ApiError> {
    if !session.principal.is_admin() {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "Недостаточно прав"));
    }
    let campaigns = crate::services::admin::list_campaigns(&state.store)
        .await
        .map_err(|error| {
            tracing::error!(?error, "campaign list failed");
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Не удалось загрузить кампании",
            )
        })?;
    Ok(Json(
        campaigns
            .into_iter()
            .map(|campaign| CampaignAdminItem {
                id: campaign.id,
                phase: campaign.phase,
                name: campaign.name,
                created_at: campaign.created_at,
                participant_count: campaign.participant_count,
                submitted_count: campaign.submitted_count,
                online_count: 0,
            })
            .collect(),
    ))
}
pub(crate) async fn admin_create_named_campaign(
    State(state): State<AppState>,
    headers: HeaderMap,
    Extension(session): Extension<AuthSession>,
    Json(payload): Json<CreateNamedCampaign>,
) -> Result<(StatusCode, Json<CreateCampaignResponse>), ApiError> {
    if !session.principal.is_admin() {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "Недостаточно прав"));
    }
    verify_csrf(&headers, &session)?;

    let name = payload.name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Название кампании должно содержать от 1 до 100 символов",
        ));
    }
    let _numbers = campaign_numbers(payload.participant_count)?;
    let created = crate::services::admin::create_named_campaign(
        &state.store,
        name,
        payload.participant_count,
    )
    .await
    .map_err(|error| {
        tracing::error!(?error, "campaign creation failed");
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Не удалось создать кампанию",
        )
    })?;

    let campaign_item = CampaignAdminItem {
        id: created.id,
        phase: CampaignPhase::Writing,
        name: created.name,
        created_at: created.created_at,
        participant_count: created.invitations.len(),
        submitted_count: 0,
        online_count: 0,
    };
    Ok((
        StatusCode::CREATED,
        Json(CreateCampaignResponse {
            campaign: campaign_item,
            invitations: created.invitations,
        }),
    ))
}


#[derive(Serialize)]
struct PhaseAdvanceErrorBody {
    code: &'static str,
    message: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    details: Option<PhaseAdvanceErrorDetails>,
}

#[derive(Serialize)]
struct PhaseAdvanceErrorDetails {
    required: usize,
    actual: usize,
}

fn phase_conflict(code: &'static str, message: &'static str) -> Response {
    (
        StatusCode::CONFLICT,
        Json(PhaseAdvanceErrorBody {
            code,
            message,
            details: None,
        }),
    )
        .into_response()
}

fn phase_advance_error(error: PhaseAdvanceError) -> Response {
    let (code, message, details) = match error {
        PhaseAdvanceError::PhaseMismatch => (
            "PHASE_MISMATCH",
            "Фаза кампании уже изменилась. Обновите данные и повторите попытку.",
            None,
        ),
        PhaseAdvanceError::AlreadyFinal => (
            "ALREADY_FINAL",
            "Кампания уже находится в финальной фазе.",
            None,
        ),
        PhaseAdvanceError::NotEnoughGreetings { required, actual } => (
            "NOT_ENOUGH_GREETINGS",
            "Недостаточно отправленных поздравлений для начала голосования.",
            Some(PhaseAdvanceErrorDetails { required, actual }),
        ),
    };
    (
        StatusCode::CONFLICT,
        Json(PhaseAdvanceErrorBody {
            code,
            message,
            details,
        }),
    )
        .into_response()
}

pub(crate) async fn admin_advance_campaign_phase(
    State(state): State<AppState>,
    headers: HeaderMap,
    Extension(session): Extension<AuthSession>,
    Path(campaign_id): Path<String>,
    Json(payload): Json<AdvanceCampaignPhaseRequest>,
) -> Response {
    if !session.principal.is_admin() {
        return ApiError::new(StatusCode::FORBIDDEN, "Недостаточно прав").into_response();
    }
    if let Err(error) = verify_csrf(&headers, &session) {
        return error.into_response();
    }

    match state
        .store
        .advance_campaign_phase(&campaign_id, &payload.expected_phase)
        .await
    {
        Ok(AdvanceCampaignPhaseOutcome::Advanced { previous, phase }) => {
            let previous_phase = CampaignPhase::parse(previous)
                .expect("store returns a validated previous campaign phase");
            let phase = CampaignPhase::parse(phase)
                .expect("store returns a validated next campaign phase");
            Json(AdvanceCampaignPhaseResponse {
                campaign_id,
                previous_phase,
                phase,
            })
            .into_response()
        }
        Ok(AdvanceCampaignPhaseOutcome::NotFound) => (
            StatusCode::NOT_FOUND,
            Json(PhaseAdvanceErrorBody {
                code: "CAMPAIGN_NOT_FOUND",
                message: "Кампания не найдена.",
                details: None,
            }),
        )
            .into_response(),
        Ok(AdvanceCampaignPhaseOutcome::Inactive) => phase_conflict(
            "CAMPAIGN_INACTIVE",
            "Нельзя изменить фазу неактивной кампании.",
        ),
        Ok(AdvanceCampaignPhaseOutcome::Rejected(error)) => phase_advance_error(error),
        Err(error) => {
            tracing::error!(?error, campaign_id = %campaign_id, "campaign phase advance failed");
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Не удалось изменить фазу кампании",
            )
            .into_response()
        }
    }
}

pub(crate) async fn admin_delete_campaign(
    State(state): State<AppState>,
    headers: HeaderMap,
    Extension(session): Extension<AuthSession>,
    axum::extract::Path(campaign_id): axum::extract::Path<String>,
    Json(payload): Json<DeleteCampaign>,
) -> Result<StatusCode, ApiError> {
    if !session.principal.is_admin() {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "Недостаточно прав"));
    }
    verify_csrf(&headers, &session)?;

    let avatar_dir = state.config.avatar_dir.clone();
    crate::services::admin::delete_campaign(
        &state.store,
        &campaign_id,
        &payload.confirm_name,
        std::path::Path::new(&avatar_dir),
    )
    .await
    .map_err(|error| match error {
        crate::services::admin::DeleteCampaignError::NotFound => {
            ApiError::new(StatusCode::NOT_FOUND, "Кампания не найдена")
        }
        crate::services::admin::DeleteCampaignError::Legacy => ApiError::new(
            StatusCode::FORBIDDEN,
            "Существующую кампанию удалить нельзя",
        ),
        crate::services::admin::DeleteCampaignError::Confirmation => {
            ApiError::new(StatusCode::BAD_REQUEST, "Название кампании не совпадает")
        }
        crate::services::admin::DeleteCampaignError::Prepare(error) => {
            tracing::error!(?error, campaign_id = %campaign_id, "campaign deletion preparation failed");
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Не удалось удалить кампанию",
            )
        }
        crate::services::admin::DeleteCampaignError::AvatarCleanup(error) => {
            tracing::error!(
                ?error,
                campaign_id = %campaign_id,
                "campaign avatar cleanup failed; deletion remains retryable"
            );
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Не удалось удалить фотографии кампании; повторите попытку",
            )
        }
        crate::services::admin::DeleteCampaignError::Finalize(error) => {
            tracing::error!(?error, campaign_id = %campaign_id, "campaign finalization failed");
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Не удалось завершить удаление кампании",
            )
        }
    })?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod campaign_validation_tests {
    use super::campaign_numbers;

    #[test]
    fn campaign_size_accepts_only_one_through_thirty_five() {
        assert_eq!(campaign_numbers(1).unwrap(), vec![1]);
        assert_eq!(campaign_numbers(35).unwrap().len(), 35);
        assert!(campaign_numbers(0).is_err());
        assert!(campaign_numbers(36).is_err());
    }
}
