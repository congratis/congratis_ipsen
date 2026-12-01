//! DTO ответов API.

use crate::prelude::*;

// Общие DTO живут в `congratis-api-types`: один источник истины для сервера и браузера.
pub(crate) use congratis_api_types::campaigns::{
    CampaignAdminItem, CampaignSummary, CreateCampaignResponse,
};
pub(crate) use congratis_api_types::greetings::{LikeResponse, RealtimeGreeting};
pub(crate) use congratis_api_types::invitations::CreatedInvitation;
pub(crate) use congratis_api_types::leaderboard::LeaderboardEntry;
pub(crate) use congratis_api_types::participants::Participant;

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

/// Вспомогательные представления полей участника для UI.
pub(crate) trait ParticipantView {
    fn avatar_url(&self) -> Option<String>;
    fn display_name(&self) -> Option<&str>;
}

impl ParticipantView for Participant {
    fn avatar_url(&self) -> Option<String> {
        self.avatar_filename
            .as_deref()
            .map(|filename| format!("/avatars/{filename}"))
    }

    fn display_name(&self) -> Option<&str> {
        self.display_name
            .as_deref()
            .filter(|name| !name.trim().is_empty())
    }
}
