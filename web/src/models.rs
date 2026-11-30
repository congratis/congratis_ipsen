//! DTO ответов API.

use crate::prelude::*;

#[derive(Clone, Deserialize)]
pub(crate) struct LeaderboardEntry {
    pub(crate) display_name: String,
    #[serde(default)]
    pub(crate) avatar_url: Option<String>,
    pub(crate) like_count: usize,
}
#[derive(Deserialize)]
pub(crate) struct LikeResponse {
    pub(crate) liked: bool,
    pub(crate) like_count: usize,
}
#[derive(Clone, Deserialize)]
pub(crate) struct RealtimeGreeting {
    pub(crate) campaign_id: String,
    pub(crate) ornament_number: i16,
    pub(crate) display_name: String,
    #[serde(default)]
    pub(crate) surname: Option<String>,
    #[serde(default)]
    pub(crate) first_name: Option<String>,
    #[serde(default)]
    pub(crate) avatar_filename: Option<String>,
    pub(crate) message: String,
}
#[derive(Clone, Deserialize)]
#[allow(dead_code)]
pub(crate) struct Participant {
    pub(crate) ornament_number: i16,
    pub(crate) activated: bool,
    pub(crate) submitted: bool,
    pub(crate) revoked: bool,
    #[serde(default)]
    pub(crate) online: bool,
    #[serde(default)]
    pub(crate) filling: bool,
    pub(crate) display_name: Option<String>,
    #[serde(default)]
    pub(crate) surname: Option<String>,
    #[serde(default)]
    pub(crate) first_name: Option<String>,
    #[serde(default)]
    pub(crate) avatar_filename: Option<String>,
    pub(crate) created_at: i64,
    pub(crate) used_at: Option<i64>,
    #[serde(default)]
    pub(crate) like_count: usize,
}
#[derive(Clone, Deserialize)]
pub(crate) struct CampaignSummary {
    pub(crate) participant_count: usize,
    pub(crate) submitted_count: usize,
    #[serde(default)]
    pub(crate) campaign_name: String,
}
#[derive(Clone, Deserialize)]
pub(crate) struct CampaignAdminItem {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) participant_count: usize,
    pub(crate) submitted_count: usize,
    #[serde(default)]
    pub(crate) online_count: usize,
}
#[derive(Clone, Deserialize)]
pub(crate) struct CreateCampaignResponse {
    pub(crate) campaign: CampaignAdminItem,
    pub(crate) invitations: Vec<CreatedInvitation>,
}
#[derive(Clone, Deserialize)]
pub(crate) struct CreatedInvitation {
    pub(crate) ornament_number: i16,
    pub(crate) token: String,
}
#[derive(Clone)]
pub(crate) struct InvitationLink {
    pub(crate) ornament_number: i16,
    pub(crate) url: String,
}

/// Однопроходная сводка по участникам кампании.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct CampaignStats {
    pub(crate) greetings: usize,
    pub(crate) photos: usize,
    pub(crate) likes: usize,
    pub(crate) activated: usize,
}

impl From<&[Participant]> for CampaignStats {
    fn from(participants: &[Participant]) -> Self {
        participants
            .iter()
            .fold(Self::default(), |mut stats, participant| {
                stats.greetings += participant.submitted as usize;
                stats.photos += participant.avatar_filename.is_some() as usize;
                stats.likes += participant.like_count;
                stats.activated += participant.activated as usize;
                stats
            })
    }
}
