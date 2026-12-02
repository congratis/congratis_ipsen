//! Application operations used by administrative HTTP handlers.
//!
//! These functions deliberately know nothing about Axum extractors, HTTP status
//! codes, cookies, or response envelopes. Feature handlers remain the transport
//! boundary and translate service failures into the public API contract.

use christmas_greetings::postgres::store::{ParticipantSummary, PgStore, LEGACY_CAMPAIGN_ID};
use congratis_api_types::campaigns::CampaignPhase;
use rand::{rngs::OsRng, RngCore};
use serde::Serialize;
use sha2::{Digest, Sha256};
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

fn random_secret() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    hex::encode(bytes)
}

fn digest(value: &str) -> String {
    hex::encode(Sha256::digest(value.as_bytes()))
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
    if !(1..=35).contains(&count) {
        anyhow::bail!("campaign size must be between 1 and 35");
    }
    let mut hashes = Vec::with_capacity(count as usize);
    let mut invitations = Vec::with_capacity(count as usize);
    for number in 1..=count {
        let token = random_secret();
        hashes.push((number, digest(&token)));
        invitations.push(CreatedInvitation {
            ornament_number: number,
            token,
        });
    }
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

pub(crate) enum CreateNamedCampaignError {
    Create(anyhow::Error),
}

/// Create a named campaign and its invitation batch. If invitation insertion
/// fails, attempt to remove the newly-created campaign and any partial rows.
pub(crate) async fn create_named_campaign(
    store: &PgStore,
    name: &str,
    count: i16,
) -> Result<CreatedNamedCampaign, CreateNamedCampaignError> {
    if !(1..=35).contains(&count) {
        return Err(CreateNamedCampaignError::Create(anyhow::anyhow!(
            "campaign size must be between 1 and 35"
        )));
    }
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(CreateNamedCampaignError::Create(anyhow::anyhow!(
            "campaign name must contain 1 to 100 characters"
        )));
    }
    let mut id_bytes = [0u8; 16];
    OsRng.fill_bytes(&mut id_bytes);
    id_bytes[6] = (id_bytes[6] & 0x0f) | 0x40;
    id_bytes[8] = (id_bytes[8] & 0x3f) | 0x80;
    let campaign_id = format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        id_bytes[0], id_bytes[1], id_bytes[2], id_bytes[3], id_bytes[4], id_bytes[5],
        id_bytes[6], id_bytes[7], id_bytes[8], id_bytes[9], id_bytes[10], id_bytes[11],
        id_bytes[12], id_bytes[13], id_bytes[14], id_bytes[15]
    );
    let mut hashes = Vec::with_capacity(count as usize);
    let mut invitations = Vec::with_capacity(count as usize);
    for number in 1..=count {
        let token = random_secret();
        hashes.push((number, digest(&token)));
        invitations.push(CreatedInvitation {
            ornament_number: number,
            token,
        });
    }
    store
        .create_campaign_with_invitations(&campaign_id, name, &hashes)
        .await
        .map_err(CreateNamedCampaignError::Create)?;
    let campaign = store
        .get_campaign(&campaign_id)
        .await
        .map_err(CreateNamedCampaignError::Create)?
        .ok_or_else(|| {
            CreateNamedCampaignError::Create(anyhow::anyhow!(
                "created campaign disappeared after commit"
            ))
        })?;
    Ok(CreatedNamedCampaign {
        id: campaign.id,
        name: campaign.name,
        created_at: campaign.created_at.timestamp(),
        invitations,
    })
}

pub(crate) enum AddCampaignInvitationsError {
    Lookup(anyhow::Error),
    InsufficientSlots,
    Insert(anyhow::Error),
}

/// Select free slots, issue credentials, and persist the batch as one service operation.
pub(crate) async fn add_campaign_invitations(
    store: &PgStore,
    campaign_id: &str,
    count: i16,
) -> Result<Vec<CreatedInvitation>, AddCampaignInvitationsError> {
    if !(1..=35).contains(&count) {
        return Err(AddCampaignInvitationsError::InsufficientSlots);
    }
    let existing = store
        .list_campaign_slots(campaign_id)
        .await
        .map_err(AddCampaignInvitationsError::Lookup)?;
    let occupied: HashSet<i16> = existing.into_iter().collect();
    let available: Vec<i16> = (1..=35)
        .filter(|number| !occupied.contains(number))
        .take(count as usize)
        .collect();
    if available.len() != count as usize {
        return Err(AddCampaignInvitationsError::InsufficientSlots);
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
    store
        .add_invitations(campaign_id, &hashes)
        .await
        .map_err(AddCampaignInvitationsError::Insert)?;
    Ok(invitations)
}

/// Reissue a legacy or campaign-scoped invitation and return its one-time token.
pub(crate) async fn reissue_invitation(
    store: &PgStore,
    campaign_id: Option<&str>,
    number: i16,
) -> anyhow::Result<Option<String>> {
    let token = random_secret();
    let token_hash = digest(&token);
    let changed = store
        .reissue_invitation(
            campaign_id.unwrap_or(LEGACY_CAMPAIGN_ID),
            number,
            &token_hash,
        )
        .await?;
    Ok(changed.then_some(token))
}

/// Revoke a legacy or campaign-scoped invitation.
pub(crate) async fn revoke_invitation(
    store: &PgStore,
    campaign_id: Option<&str>,
    number: i16,
) -> anyhow::Result<bool> {
    store
        .revoke_invitation(campaign_id.unwrap_or(LEGACY_CAMPAIGN_ID), number)
        .await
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
