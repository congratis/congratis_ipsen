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

/// Преобразует SSE DTO в модель поздравления участника.
pub(crate) fn greeting_from_event(event: RealtimeGreeting) -> Greeting {
    Greeting {
        ornament_number: event.ornament_number,
        display_name: event.display_name,
        surname: event.surname.unwrap_or_default(),
        first_name: event.first_name.unwrap_or_default(),
        avatar_url: event
            .avatar_filename
            .map(|filename| format!("/avatars/{filename}")),
        message: event.message,
        like_count: 0,
        liked_by_me: false,
    }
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

#[cfg(test)]
mod campaign_stats_tests {
    use super::{CampaignStats, Participant};

    fn participant(submitted: bool, photo: bool, activated: bool, likes: usize) -> Participant {
        Participant {
            ornament_number: 1,
            activated,
            submitted,
            revoked: false,
            online: false,
            filling: false,
            display_name: None,
            surname: None,
            first_name: None,
            avatar_filename: photo.then(|| "avatar.webp".to_owned()),
            created_at: 0,
            used_at: None,
            like_count: likes,
        }
    }

    #[test]
    fn aggregates_campaign_stats_in_one_pass() {
        let participants = [
            participant(true, true, true, 3),
            participant(false, false, true, 2),
            participant(true, true, false, 1),
        ];

        assert_eq!(
            CampaignStats::from(participants.as_slice()),
            CampaignStats {
                greetings: 2,
                photos: 2,
                likes: 6,
                activated: 2,
            }
        );
    }

    #[test]
    fn empty_campaign_stats_are_zeroed() {
        assert_eq!(CampaignStats::from([].as_slice()), CampaignStats::default());
    }
}
