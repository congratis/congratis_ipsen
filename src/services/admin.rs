//! Application operations used by administrative HTTP handlers.
//!
//! These functions deliberately know nothing about Axum extractors, HTTP status
//! codes, cookies, or response envelopes. Feature handlers remain the transport
//! boundary and translate service failures into the public API contract.

use crate::shared::crypto::{
    derive_invitation_token, digest, issue_invitation_token, link_secret, random_secret,
};
use christmas_greetings::postgres::store::{ParticipantSummary, PgStore};
use congratis_api_types::campaigns::CampaignPhase;
use congratis_api_types::invitations::{CampaignLinks, InvitationLinkItem};
use congratis_domain::validate_campaign_size;
use rand::{rngs::OsRng, RngCore};
use serde::Serialize;
use std::{collections::HashSet, path::Path};

/// Return all participants for the legacy administrator overview.
pub(crate) async fn list_participants(store: &PgStore) -> anyhow::Result<Vec<ParticipantSummary>> {
    store.list_participants().await
}

/// Return participants belonging to a specific campaign.
pub(crate) async fn list_campaign_participants(
    store: &PgStore,
    campaign_id: &str,
) -> anyhow::Result<Vec<ParticipantSummary>> {
    store.list_campaign_participants(campaign_id).await
}

/// Read model returned to the administrator campaign list.
pub(crate) struct CampaignListItem {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) created_at: i64,
    pub(crate) participant_count: usize,
    pub(crate) submitted_count: usize,
    pub(crate) phase: CampaignPhase,
}

pub(crate) struct CampaignSummary {
    pub(crate) participant_count: usize,
    pub(crate) submitted_count: usize,
    pub(crate) campaign_name: String,
    pub(crate) phase: CampaignPhase,
}

/// Build the administrator campaign list from PostgreSQL's normalized read model.
pub(crate) async fn list_campaigns(store: &PgStore) -> anyhow::Result<Vec<CampaignListItem>> {
    store
        .list_campaigns()
        .await?
        .into_iter()
        .map(|campaign| {
            let phase = CampaignPhase::parse(&campaign.phase)
                .ok_or_else(|| anyhow::anyhow!("unknown campaign phase: {}", campaign.phase))?;
            Ok(CampaignListItem {
                id: campaign.id,
                name: campaign.name,
                created_at: campaign.created_at.timestamp(),
                participant_count: usize::try_from(campaign.participant_count)
                    .unwrap_or(usize::MAX),
                submitted_count: usize::try_from(campaign.submitted_count).unwrap_or(usize::MAX),
                phase,
            })
        })
        .collect()
}

/// Build the participant-facing campaign summary read model.
pub(crate) async fn campaign_summary(
    store: &PgStore,
    campaign_id: &str,
) -> anyhow::Result<CampaignSummary> {
    let participants = store.list_campaign_participants(campaign_id).await?;
    let participant_count = participants.len();
    let submitted_count = participants.iter().filter(|item| item.submitted).count();
    let campaign = store
        .get_campaign(campaign_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("campaign not found: {campaign_id}"))?;
    let phase = CampaignPhase::parse(&campaign.phase)
        .ok_or_else(|| anyhow::anyhow!("unknown campaign phase: {}", campaign.phase))?;
    Ok(CampaignSummary {
        participant_count,
        submitted_count,
        campaign_name: campaign.name,
        phase,
    })
}

/// Generate one-time invitation tokens and their persisted digests.
fn issue_invitations(
    campaign_id: &str,
    numbers: impl IntoIterator<Item = i16>,
) -> (Vec<(i16, String)>, Vec<CreatedInvitation>) {
    numbers
        .into_iter()
        .map(|number| (number, issue_invitation_token(campaign_id, number, 0)))
        .map(|(number, token)| {
            (
                (number, digest(&token)),
                CreatedInvitation {
                    ornament_number: number,
                    token,
                },
            )
        })
        .unzip()
}

#[derive(Serialize)]
pub(crate) struct CreatedInvitation {
    pub(crate) ornament_number: i16,
    pub(crate) token: String,
}

/// Create invitations for the legacy campaign and persist only token digests.
pub(crate) async fn create_legacy_campaign(
    store: &PgStore,
    count: i16,
) -> anyhow::Result<Vec<CreatedInvitation>> {
    validate_campaign_size(count).map_err(|_| anyhow::anyhow!("invalid campaign size"))?;
    let (hashes, invitations) = issue_invitations(congratis_domain::LEGACY_CAMPAIGN_ID, 1..=count);
    store
        .create_legacy_campaign_with_invitations(&hashes)
        .await?;
    Ok(invitations)
}

pub(crate) struct CreatedNamedCampaign {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) created_at: i64,
    pub(crate) invitations: Vec<CreatedInvitation>,
}

/// Create a named campaign and its invitation batch. If invitation insertion
/// fails, attempt to remove the newly-created campaign and any partial rows.
pub(crate) async fn create_named_campaign(
    store: &PgStore,
    name: &str,
    count: i16,
) -> anyhow::Result<CreatedNamedCampaign> {
    validate_campaign_size(count).map_err(|_| anyhow::anyhow!("invalid campaign size"))?;
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        anyhow::bail!("campaign name must contain 1 to 100 characters");
    }
    let mut id_bytes = [0u8; 16];
    OsRng.fill_bytes(&mut id_bytes);
    id_bytes[6] = (id_bytes[6] & 0x0f) | 0x40;
    id_bytes[8] = (id_bytes[8] & 0x3f) | 0x80;
    let campaign_id = format!(
        "{}-{}-{}-{}-{}",
        hex::encode(&id_bytes[0..4]),
        hex::encode(&id_bytes[4..6]),
        hex::encode(&id_bytes[6..8]),
        hex::encode(&id_bytes[8..10]),
        hex::encode(&id_bytes[10..16]),
    );
    let (hashes, invitations) = issue_invitations(&campaign_id, 1..=count);
    store
        .create_campaign_with_invitations(&campaign_id, name, &hashes)
        .await?;
    let campaign = store
        .get_campaign(&campaign_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("created campaign disappeared after commit"))?;
    Ok(CreatedNamedCampaign {
        id: campaign.id,
        name: campaign.name,
        created_at: campaign.created_at.timestamp(),
        invitations,
    })
}

pub(crate) enum AddCampaignInvitationsError {
    Lookup(anyhow::Error),
    InvalidCount,
    InsufficientSlots,
    Insert(anyhow::Error),
}

/// Select free slots, issue credentials, and persist the batch as one service operation.
pub(crate) async fn add_campaign_invitations(
    store: &PgStore,
    campaign_id: &str,
    count: i16,
) -> Result<Vec<CreatedInvitation>, AddCampaignInvitationsError> {
    if validate_campaign_size(count).is_err() {
        return Err(AddCampaignInvitationsError::InvalidCount);
    }
    let existing = store
        .list_campaign_slots(campaign_id)
        .await
        .map_err(AddCampaignInvitationsError::Lookup)?;
    let occupied: HashSet<i16> = existing.into_iter().collect();
    let available: Vec<i16> = (congratis_domain::MIN_CAMPAIGN_PARTICIPANTS
        ..=congratis_domain::MAX_CAMPAIGN_PARTICIPANTS)
        .filter(|number| !occupied.contains(number))
        .take(count as usize)
        .collect();
    if available.len() != count as usize {
        return Err(AddCampaignInvitationsError::InsufficientSlots);
    }

    let (hashes, invitations) = issue_invitations(campaign_id, available);
    store
        .add_invitations(campaign_id, &hashes)
        .await
        .map_err(AddCampaignInvitationsError::Insert)?;
    Ok(invitations)
}

/// Reissue a legacy or campaign-scoped invitation and return its replacement token.
pub(crate) async fn reissue_invitation(
    store: &PgStore,
    campaign_id: &str,
    number: i16,
) -> anyhow::Result<Option<String>> {
    let Some(secret) = link_secret() else {
        // Без `INVITATION_LINK_SECRET` токен случаен и не восстанавливается:
        // он возвращается только в ответе на перевыпуск.
        let token = random_secret();
        let changed = store
            .reissue_invitation(campaign_id, number, &digest(&token))
            .await?;
        return Ok(changed.then_some(token));
    };
    let epoch = store
        .reissue_invitation_with_epoch(campaign_id, number, |epoch| {
            digest(&derive_invitation_token(secret, campaign_id, number, epoch))
        })
        .await?;
    Ok(epoch.map(|epoch| derive_invitation_token(secret, campaign_id, number, epoch)))
}

/// Страница «Ссылки»: участники, активность и постоянные ссылки. Доступна администратору
/// на любой фазе кампании.
pub(crate) async fn campaign_links(
    store: &PgStore,
    campaign_id: &str,
) -> anyhow::Result<Option<CampaignLinks>> {
    let Some(campaign) = store.get_campaign(campaign_id).await? else {
        return Ok(None);
    };
    let records = store.list_campaign_link_records(campaign_id).await?;
    let submitted = records.iter().filter(|record| record.submitted).count();
    let secret = link_secret();
    let items = records
        .into_iter()
        .map(|record| {
            // Токен отдаётся только если он действительно вычисляется из секрета:
            // старые (случайные) токены восстановить нельзя.
            let token = secret
                .filter(|_| !record.revoked)
                .map(|secret| {
                    derive_invitation_token(
                        secret,
                        campaign_id,
                        record.slot_number,
                        record.token_epoch,
                    )
                })
                .filter(|token| digest(token) == record.token_hash);
            InvitationLinkItem {
                ornament_number: record.slot_number,
                activated: record.activated,
                submitted: record.submitted,
                revoked: record.revoked,
                surname: record.surname,
                first_name: record.first_name,
                avatar_filename: record.avatar_filename,
                created_at: record.created_at.timestamp(),
                activated_at: record.activated_at.map(|value| value.timestamp()),
                entry_count: u32::try_from(record.entry_count).unwrap_or(0),
                last_entry_at: record.last_entry_at.map(|value| value.timestamp()),
                likes_given: u32::try_from(record.likes_given).unwrap_or(u32::MAX),
                token,
            }
        })
        .collect();
    Ok(Some(CampaignLinks {
        phase: campaign.phase,
        likes_limit: u32::try_from(congratis_domain::voting_like_limit(submitted)).unwrap_or(0),
        items,
    }))
}

/// Revoke a legacy or campaign-scoped invitation.
pub(crate) async fn revoke_invitation(
    store: &PgStore,
    campaign_id: &str,
    number: i16,
) -> anyhow::Result<bool> {
    store.revoke_invitation(campaign_id, number).await
}

/// Errors produced while deleting a named campaign and its filesystem assets.
pub(crate) enum DeleteCampaignError {
    NotFound,
    Legacy,
    Confirmation,
    Prepare(anyhow::Error),
    AvatarCleanup(std::io::Error),
    Finalize(anyhow::Error),
}

fn is_managed_avatar_filename(filename: &str) -> bool {
    let Some(stem) = filename.strip_suffix(".png") else {
        return false;
    };
    stem.len() == 32 && stem.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub(crate) async fn remove_campaign_avatar_files(
    directory: &Path,
    filenames: &[String],
) -> std::io::Result<()> {
    let mut first_error = None;
    for filename in filenames {
        // Database values are not trusted as filesystem paths.
        if !is_managed_avatar_filename(filename) {
            tracing::warn!(filename, "skipping invalid stored avatar filename");
            continue;
        }
        match tokio::fs::remove_file(directory.join(filename)).await {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) if first_error.is_none() => first_error = Some(error),
            Err(_) => {}
        }
    }
    match first_error {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

/// Coordinate retry-safe campaign deletion, including persisted avatar cleanup.
pub(crate) async fn delete_campaign(
    store: &PgStore,
    campaign_id: &str,
    confirmation: &str,
    avatar_directory: &Path,
) -> Result<(), DeleteCampaignError> {
    let avatar_filenames = store
        .prepare_campaign_deletion(campaign_id, confirmation)
        .await
        .map_err(|error| {
            let message = error.to_string();
            if message.contains("legacy campaign") {
                DeleteCampaignError::Legacy
            } else if message.contains("confirmation") {
                DeleteCampaignError::Confirmation
            } else {
                DeleteCampaignError::Prepare(error)
            }
        })?
        .ok_or(DeleteCampaignError::NotFound)?;

    // The store persists the filename snapshot before deleting invitation rows.
    // File deletion is idempotent, so a retry safely ignores already-missing files.
    remove_campaign_avatar_files(avatar_directory, &avatar_filenames)
        .await
        .map_err(DeleteCampaignError::AvatarCleanup)?;

    let finalized = store
        .finalize_campaign_deletion(campaign_id)
        .await
        .map_err(DeleteCampaignError::Finalize)?;
    if !finalized {
        return Err(DeleteCampaignError::NotFound);
    }
    Ok(())
}

#[cfg(test)]
mod campaign_avatar_filename_tests {
    use super::is_managed_avatar_filename;

    #[test]
    fn only_managed_png_filenames_are_accepted() {
        assert!(is_managed_avatar_filename(
            "0123456789abcdef0123456789abcdef.png"
        ));
        assert!(is_managed_avatar_filename(
            "0123456789ABCDEF0123456789ABCDEF.png"
        ));
        assert!(!is_managed_avatar_filename(
            "../0123456789abcdef0123456789abcdef.png"
        ));
        assert!(!is_managed_avatar_filename(
            "0123456789abcdef0123456789abcdef.jpg"
        ));
        assert!(!is_managed_avatar_filename("short.png"));
    }
}
