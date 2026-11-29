use crate::features::auth::verify_csrf;
use crate::{remove_campaign_avatar_files, ApiError, AppState};
use axum::{
    extract::{Extension, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use christmas_greetings::store::AuthSession;
use congratis_domain::validate_campaign_size;
use serde::{Deserialize, Serialize};
use std::env;

#[derive(Serialize)]
pub(crate) struct CampaignSummary {
    participant_count: usize,
    submitted_count: usize,
    campaign_name: String,
}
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
pub(crate) struct CampaignAdminItem {
    id: String,
    name: String,
    created_at: i64,
    participant_count: usize,
    submitted_count: usize,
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
        .campaign_id
        .as_deref()
        .unwrap_or(christmas_greetings::store::LEGACY_CAMPAIGN_ID);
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
    if session.role != "admin" {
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
    if session.role != "admin" {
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
                name: campaign.name,
                created_at: campaign.created_at,
                participant_count: campaign.participant_count,
                submitted_count: campaign.submitted_count,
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
    if session.role != "admin" {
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
    .map_err(|error| match error {
        crate::services::admin::CreateNamedCampaignError::Create(error) => {
            tracing::error!(?error, "campaign creation failed");
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Не удалось создать кампанию",
            )
        }
        crate::services::admin::CreateNamedCampaignError::Invitations {
            source,
            cleanup_error,
        } => {
            tracing::error!(
                ?source,
                ?cleanup_error,
                "campaign invitation creation failed; cleanup attempted"
            );
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                if cleanup_error.is_some() {
                    "Кампания создана, но приглашения не созданы; очистка не завершена, обратитесь к администратору"
                } else {
                    "Не удалось создать приглашения; кампания автоматически удалена"
                },
            )
        }
    })?;

    let campaign_item = CampaignAdminItem {
        id: created.id,
        name: created.name,
        created_at: created.created_at,
        participant_count: created.invitations.len(),
        submitted_count: 0,
    };
    Ok((
        StatusCode::CREATED,
        Json(CreateCampaignResponse {
            campaign: campaign_item,
            invitations: created.invitations,
        }),
    ))
}

pub(crate) async fn admin_delete_campaign(
    State(state): State<AppState>,
    headers: HeaderMap,
    Extension(session): Extension<AuthSession>,
    axum::extract::Path(campaign_id): axum::extract::Path<String>,
    Json(payload): Json<DeleteCampaign>,
) -> Result<StatusCode, ApiError> {
    if session.role != "admin" {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "Недостаточно прав"));
    }
    verify_csrf(&headers, &session)?;

    let avatar_filenames = state
        .store
        .prepare_campaign_deletion(&campaign_id, &payload.confirm_name)
        .await
        .map_err(|error| {
            let message = error.to_string();
            if message.contains("legacy campaign") {
                ApiError::new(
                    StatusCode::FORBIDDEN,
                    "Существующую кампанию удалить нельзя",
                )
            } else if message.contains("confirmation") {
                ApiError::new(StatusCode::BAD_REQUEST, "Название кампании не совпадает")
            } else {
                tracing::error!(?error, campaign_id = %campaign_id, "campaign deletion failed");
                ApiError::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Не удалось удалить кампанию",
                )
            }
        })?;
    let Some(avatar_filenames) = avatar_filenames else {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "Кампания не найдена"));
    };

    let avatar_dir = env::var("AVATAR_DIR").unwrap_or_else(|_| "/data/avatars".to_owned());
    if let Err(error) =
        remove_campaign_avatar_files(std::path::Path::new(&avatar_dir), &avatar_filenames).await
    {
        // Keep the campaign in "deleting" state with its persisted filename
        // snapshot. A subsequent request can retry filesystem cleanup safely.
        tracing::error!(
            ?error,
            campaign_id = %campaign_id,
            "campaign avatar cleanup failed; deletion remains retryable"
        );
        return Err(ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Не удалось удалить фотографии кампании; повторите попытку",
        ));
    }

    let finalized = state
        .store
        .finalize_campaign_deletion(&campaign_id)
        .await
        .map_err(|error| {
            tracing::error!(?error, campaign_id = %campaign_id, "campaign finalization failed");
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Не удалось завершить удаление кампании",
            )
        })?;
    if !finalized {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "Кампания не найдена"));
    }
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
