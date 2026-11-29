use crate::features::auth::{digest, random_secret, verify_csrf};
use crate::{remove_campaign_avatar_files, ApiError, AppState};
use axum::{
    extract::{Extension, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use christmas_greetings::store::AuthSession;
use congratis_domain::validate_campaign_size;
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, env};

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

#[derive(Serialize)]
pub(crate) struct CreatedInvitation {
    ornament_number: i16,
    token: String,
}

fn campaign_numbers(count: i16) -> Result<Vec<i16>, ApiError> {
    if validate_campaign_size(count).is_err() {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Количество участников должно быть от 1 до 35",
        ));
    }
    Ok((1..=count).collect())
}

fn add_campaign_count(
    counts: &mut HashMap<String, (usize, usize)>,
    campaign_id: Option<&str>,
    submitted: bool,
) {
    let campaign_id = campaign_id
        .unwrap_or(christmas_greetings::store::LEGACY_CAMPAIGN_ID)
        .to_owned();
    let entry = counts.entry(campaign_id).or_default();
    entry.0 += 1;
    if submitted {
        entry.1 += 1;
    }
}
fn random_campaign_id() -> String {
    let mut bytes = [0u8; 16];
    OsRng.fill_bytes(&mut bytes);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        bytes[8], bytes[9], bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15]
    )
}

pub(crate) async fn campaign_summary(
    State(state): State<AppState>,
    Extension(session): Extension<AuthSession>,
) -> Result<Json<CampaignSummary>, ApiError> {
    let campaign_id = session
        .campaign_id
        .as_deref()
        .unwrap_or(christmas_greetings::store::LEGACY_CAMPAIGN_ID);
    let participants = state
        .store
        .list_campaign_participants(campaign_id)
        .await
        .map_err(|e| {
            tracing::error!(?e, "campaign summary lookup failed");
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Не удалось загрузить состояние кампании",
            )
        })?;
    let participant_count = participants.len();
    let submitted_count = participants
        .iter()
        .filter(|participant| participant.submitted)
        .count();
    let campaign_name = state
        .store
        .get_campaign(campaign_id)
        .await
        .map_err(|e| {
            tracing::error!(?e, "campaign title lookup failed");
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Не удалось загрузить название кампании",
            )
        })?
        .map(|campaign| campaign.name)
        .unwrap_or_else(|| "Congratis".to_owned());
    Ok(Json(CampaignSummary {
        participant_count,
        submitted_count,
        campaign_name,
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

    let numbers = campaign_numbers(payload.participant_count)?;
    let mut invitations = Vec::with_capacity(numbers.len());
    let mut created = Vec::with_capacity(numbers.len());
    for number in numbers {
        let token = random_secret();
        invitations.push((number, digest(&token)));
        created.push(CreatedInvitation {
            ornament_number: number,
            token,
        });
    }
    state
        .store
        .insert_invitations(&invitations)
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
    let campaigns = state.store.list_campaigns().await.map_err(|error| {
        tracing::error!(?error, "campaign list failed");
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Не удалось загрузить кампании",
        )
    })?;
    // One table read for all campaigns replaces the previous per-campaign
    // participant lookup (N+1). Counts only need invitation state, not likes.
    let ornaments = state.store.list_ornaments().await.map_err(|error| {
        tracing::error!(?error, "campaign invitation counts lookup failed");
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Не удалось загрузить данные кампании",
        )
    })?;
    let mut counts = HashMap::<String, (usize, usize)>::new();
    for ornament in ornaments {
        add_campaign_count(&mut counts, ornament.campaign_id.as_deref(), ornament.used);
    }

    let items = campaigns
        .into_iter()
        .map(|campaign| {
            let (participant_count, submitted_count) =
                counts.get(&campaign.id).copied().unwrap_or_default();
            CampaignAdminItem {
                id: campaign.id,
                name: campaign.name,
                created_at: campaign.created_at,
                participant_count,
                submitted_count,
            }
        })
        .collect();
    Ok(Json(items))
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
    let numbers = campaign_numbers(payload.participant_count)?;
    let campaign_id = random_campaign_id();
    let campaign = state
        .store
        .create_campaign(&campaign_id, name)
        .await
        .map_err(|error| {
            tracing::error!(?error, "campaign creation failed");
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Не удалось создать кампанию",
            )
        })?;

    let mut hashes = Vec::with_capacity(numbers.len());
    let mut invitations = Vec::with_capacity(numbers.len());
    for number in numbers {
        let token = random_secret();
        hashes.push((number, digest(&token)));
        invitations.push(CreatedInvitation {
            ornament_number: number,
            token,
        });
    }
    if let Err(error) = state
        .store
        .insert_campaign_invitations(&campaign_id, &hashes)
        .await
    {
        tracing::error!(?error, campaign_id = %campaign_id, "campaign invitations creation failed after campaign record creation");
        return Err(ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "Кампания создана, но не удалось создать приглашения; повторите операцию после проверки кампании"));
    }

    let campaign_item = CampaignAdminItem {
        id: campaign.id,
        name: campaign.name,
        created_at: campaign.created_at,
        participant_count: invitations.len(),
        submitted_count: 0,
    };
    Ok((
        StatusCode::CREATED,
        Json(CreateCampaignResponse {
            campaign: campaign_item,
            invitations,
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
    use super::{add_campaign_count, campaign_numbers};
    use std::collections::HashMap;

    #[test]
    fn campaign_size_accepts_only_one_through_thirty_five() {
        assert_eq!(campaign_numbers(1).unwrap(), vec![1]);
        assert_eq!(campaign_numbers(35).unwrap().len(), 35);
        assert!(campaign_numbers(0).is_err());
        assert!(campaign_numbers(36).is_err());
    }

    #[test]
    fn campaign_counts_include_all_invitations_and_track_submissions() {
        let mut counts = HashMap::new();
        add_campaign_count(&mut counts, Some("campaign-a"), false);
        add_campaign_count(&mut counts, Some("campaign-a"), true);
        add_campaign_count(&mut counts, Some("campaign-b"), true);
        add_campaign_count(&mut counts, None, false);

        assert_eq!(counts.get("campaign-a"), Some(&(2, 1)));
        assert_eq!(counts.get("campaign-b"), Some(&(1, 1)));
        assert_eq!(
            counts.get(christmas_greetings::store::LEGACY_CAMPAIGN_ID),
            Some(&(1, 0))
        );
    }
}

