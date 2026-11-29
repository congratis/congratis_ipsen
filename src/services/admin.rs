//! Application operations used by administrative HTTP handlers.
//!
//! These functions deliberately know nothing about Axum extractors, HTTP status
//! codes, cookies, or response envelopes. Feature handlers remain the transport
//! boundary and translate storage failures into the public API contract.

use christmas_greetings::store::{ParticipantSummary, Store};

/// Return all participants for the legacy administrator overview.
pub(crate) async fn list_participants(store: &Store) -> anyhow::Result<Vec<ParticipantSummary>> {
    store.list_participants().await
}

/// Return participants belonging to a specific campaign.
pub(crate) async fn list_campaign_participants(
    store: &Store,
    campaign_id: &str,
) -> anyhow::Result<Vec<ParticipantSummary>> {
    store.list_campaign_participants(campaign_id).await
}

use christmas_greetings::store::{Campaign, Ornament};
use std::collections::HashMap;

/// Read model returned to the administrator campaign list.
pub(crate) struct CampaignListItem {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) created_at: i64,
    pub(crate) participant_count: usize,
    pub(crate) submitted_count: usize,
}

pub(crate) struct CampaignSummary {
    pub(crate) participant_count: usize,
    pub(crate) submitted_count: usize,
    pub(crate) campaign_name: String,
}

fn campaign_counts(ornaments: &[Ornament]) -> HashMap<String, (usize, usize)> {
    let mut counts = HashMap::<String, (usize, usize)>::new();
    for ornament in ornaments {
        let id = ornament
            .campaign_id
            .as_deref()
            .unwrap_or(christmas_greetings::store::LEGACY_CAMPAIGN_ID)
            .to_owned();
        let entry = counts.entry(id).or_default();
        entry.0 += 1;
        if ornament.used {
            entry.1 += 1;
        }
    }
    counts
}

/// Build the administrator campaign list using one bounded ornaments read.
pub(crate) async fn list_campaigns(store: &Store) -> anyhow::Result<Vec<CampaignListItem>> {
    let campaigns: Vec<Campaign> = store.list_campaigns().await?;
    let ornaments = store.list_ornaments().await?;
    let counts = campaign_counts(&ornaments);
    Ok(campaigns
        .into_iter()
        .map(|campaign| {
            let (participant_count, submitted_count) =
                counts.get(&campaign.id).copied().unwrap_or_default();
            CampaignListItem {
                id: campaign.id,
                name: campaign.name,
                created_at: campaign.created_at,
                participant_count,
                submitted_count,
            }
        })
        .collect())
}

/// Build the participant-facing campaign summary read model.
pub(crate) async fn campaign_summary(
    store: &Store,
    campaign_id: &str,
) -> anyhow::Result<CampaignSummary> {
    let participants = store.list_campaign_participants(campaign_id).await?;
    let participant_count = participants.len();
    let submitted_count = participants.iter().filter(|item| item.submitted).count();
    let campaign_name = store
        .get_campaign(campaign_id)
        .await?
        .map(|campaign| campaign.name)
        .unwrap_or_else(|| "Congratis".to_owned());
    Ok(CampaignSummary {
        participant_count,
        submitted_count,
        campaign_name,
    })
}

/// Reissue a legacy or campaign-scoped invitation with an already-hashed token.
pub(crate) async fn reissue_invitation(
    store: &Store,
    campaign_id: Option<&str>,
    number: i16,
    token_hash: &str,
) -> anyhow::Result<bool> {
    match campaign_id {
        Some(campaign_id) => {
            store
                .reissue_campaign_invitation(campaign_id, number, token_hash)
                .await
        }
        None => store.reissue_invitation(number, token_hash).await,
    }
}

/// Revoke a legacy or campaign-scoped invitation.
pub(crate) async fn revoke_invitation(
    store: &Store,
    campaign_id: Option<&str>,
    number: i16,
) -> anyhow::Result<bool> {
    match campaign_id {
        Some(campaign_id) => store.revoke_campaign_invitation(campaign_id, number).await,
        None => store.revoke_invitation(number).await,
    }
}
