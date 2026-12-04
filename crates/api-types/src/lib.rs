//! Transport DTOs shared by the HTTP backend and browser client.
//!
//! Feature-specific DTOs are grouped here while the application is being split
//! into feature modules. These types deliberately contain no Axum, ReQL or DOM
//! dependencies.

pub mod auth {
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
    #[serde(rename_all = "snake_case")]
    pub enum Role {
        Participant,
        Admin,
    }

    impl Role {
        pub const fn is_admin(self) -> bool {
            matches!(self, Self::Admin)
        }

        pub const fn is_participant(self) -> bool {
            matches!(self, Self::Participant)
        }
    }

    #[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
    pub struct User {
        pub subject_id: String,
        pub role: Role,
        pub csrf_token: String,
    }

    #[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
    pub struct ParticipantExchange {
        pub token: String,
    }

    #[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
    pub struct AdminLogin {
        pub username: String,
        pub password: String,
    }

    #[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
    pub struct MeResponse {
        pub subject_id: String,
        pub role: Role,
        pub csrf_token: String,
    }
}

pub mod greetings {
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
    pub struct Greeting {
        #[serde(default)]
        pub id: String,
        pub ornament_number: i16,
        #[serde(skip_serializing_if = "String::is_empty")]
        pub display_name: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        pub surname: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        pub first_name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub avatar_url: Option<String>,
        pub message: String,
        #[serde(default, skip_serializing_if = "is_zero")]
        pub like_count: usize,
        #[serde(default)]
        pub liked_by_me: bool,
        #[serde(default)]
        pub is_mine: bool,
        #[serde(default)]
        pub can_like: bool,
    }

    fn is_zero(value: &usize) -> bool {
        *value == 0
    }

    #[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
    #[serde(tag = "phase", rename_all = "snake_case")]
    pub enum GreetingsResponse {
        Writing { items: Vec<WritingGreeting> },
        Voting { items: Vec<VotingGreeting> },
        Presentation { items: Vec<PresentationGreeting> },
    }

    impl GreetingsResponse {
        pub const fn phase(&self) -> super::campaigns::CampaignPhase {
            match self {
                Self::Writing { .. } => super::campaigns::CampaignPhase::Writing,
                Self::Voting { .. } => super::campaigns::CampaignPhase::Voting,
                Self::Presentation { .. } => super::campaigns::CampaignPhase::Presentation,
            }
        }
    }

    #[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
    pub struct WritingGreeting {
        pub id: String,
        pub ornament_number: i16,
        pub is_mine: bool,
        pub message: String,
        pub author: GreetingAuthor,
    }

    #[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
    pub struct VotingGreeting {
        pub id: String,
        pub ornament_number: i16,
        pub message: String,
        pub liked_by_me: bool,
        pub is_mine: bool,
        pub can_like: bool,
    }

    #[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
    pub struct GreetingAuthor {
        pub display_name: String,
        pub surname: String,
        pub first_name: String,
        pub avatar_url: Option<String>,
    }

    #[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
    pub struct PresentationGreeting {
        pub id: String,
        pub ornament_number: i16,
        pub message: String,
        pub author: GreetingAuthor,
        #[serde(default, skip_serializing_if = "is_zero")]
        pub like_count: usize,
    }

    #[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
    pub struct SubmitGreeting {
        pub surname: String,
        pub first_name: String,
        pub message: String,
        #[serde(default)]
        pub avatar_data_url: Option<String>,
    }

    /// Public activity metadata; greeting message bodies are deliberately excluded.
    ///
    /// `participant_number` is the original roster slot. It is intentionally
    /// named differently from `VotingGreeting::ornament_number`, which is a
    /// per-session synthetic card position and cannot be joined to this DTO.
    #[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
    pub struct GreetingActivity {
        pub participant_number: i16,
        pub author: GreetingAuthor,
        pub submitted_at: i64,
    }

    #[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
    pub struct ActivityFeed {
        pub submitted_count: usize,
        pub items: Vec<GreetingActivity>,
    }

    #[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
    pub struct LikeResponse {
        pub liked: bool,
        #[serde(default, skip_serializing_if = "is_zero")]
        pub like_count: usize,
    }
}

pub mod campaigns {
    use serde::{Deserialize, Serialize};

    /// User-facing campaign phase. Lifecycle status (active/deleting) is separate.
    #[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
    #[serde(rename_all = "snake_case")]
    pub enum CampaignPhase {
        Writing,
        Voting,
        Presentation,
    }

    impl CampaignPhase {
        /// Короткая подпись фазы для интерфейса кампании.
        pub const fn label(self) -> &'static str {
            match self {
                Self::Writing => "Сбор",
                Self::Voting => "Голосование",
                Self::Presentation => "Презентация",
            }
        }

        /// Единая подпись этапа для административных представлений.
        pub const fn stage_label(self) -> &'static str {
            match self {
                Self::Writing => "ЭТАП 1 ИЗ 3 · WRITING",
                Self::Voting => "ЭТАП 2 ИЗ 3 · VOTING",
                Self::Presentation => "ЭТАП 3 ИЗ 3 · PRESENTATION",
            }
        }

        pub const fn as_str(self) -> &'static str {
            match self {
                Self::Writing => "writing",
                Self::Voting => "voting",
                Self::Presentation => "presentation",
            }
        }

        pub const fn next(self) -> Option<Self> {
            match self {
                Self::Writing => Some(Self::Voting),
                Self::Voting => Some(Self::Presentation),
                Self::Presentation => None,
            }
        }

        pub fn parse(value: &str) -> Option<Self> {
            match value {
                "writing" => Some(Self::Writing),
                "voting" => Some(Self::Voting),
                "presentation" => Some(Self::Presentation),
                _ => None,
            }
        }
    }

    #[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
    pub struct CampaignSummary {
        pub phase: CampaignPhase,
        pub participant_count: usize,
        pub submitted_count: usize,
        #[serde(default)]
        pub campaign_name: String,
    }

    #[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
    pub struct CampaignAdminItem {
        pub id: String,
        pub phase: CampaignPhase,
        pub name: String,
        #[serde(default)]
        pub created_at: i64,
        pub participant_count: usize,
        pub submitted_count: usize,
        #[serde(default)]
        pub online_count: usize,
    }

    #[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
    pub struct CreateCampaignResponse {
        pub campaign: CampaignAdminItem,
        pub invitations: Vec<super::invitations::CreatedInvitation>,
    }

    #[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
    pub struct AdvanceCampaignPhaseRequest {
        pub expected_phase: String,
    }

    #[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
    pub struct AdvanceCampaignPhaseResponse {
        pub campaign_id: String,
        pub previous_phase: CampaignPhase,
        pub phase: CampaignPhase,
    }
}

pub mod invitations {
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
    pub struct CreatedInvitation {
        pub ornament_number: i16,
        pub token: String,
    }

    /// Строка страницы «Ссылки кампании» (только для администратора).
    #[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
    pub struct InvitationLinkItem {
        pub ornament_number: i16,
        pub activated: bool,
        pub submitted: bool,
        pub revoked: bool,
        #[serde(default)]
        pub surname: Option<String>,
        #[serde(default)]
        pub first_name: Option<String>,
        #[serde(default)]
        pub avatar_filename: Option<String>,
        pub created_at: i64,
        #[serde(default)]
        pub activated_at: Option<i64>,
        pub entry_count: u32,
        #[serde(default)]
        pub last_entry_at: Option<i64>,
        pub likes_given: u32,
        /// `None`: ссылка недоступна (отозвана или выдана до включения постоянных ссылок;
        /// такую приглашение нужно перевыпустить).
        #[serde(default)]
        pub token: Option<String>,
    }

    #[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
    pub struct CampaignLinks {
        pub phase: String,
        /// Бюджет лайков участника в этой кампании («N из M»).
        pub likes_limit: u32,
        pub items: Vec<InvitationLinkItem>,
    }
}

pub mod participants {
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
    pub struct Participant {
        pub ornament_number: i16,
        pub activated: bool,
        pub submitted: bool,
        pub revoked: bool,
        #[serde(default)]
        pub online: bool,
        #[serde(default)]
        pub filling: bool,
        #[serde(default)]
        pub display_name: Option<String>,
        #[serde(default)]
        pub surname: Option<String>,
        #[serde(default)]
        pub first_name: Option<String>,
        #[serde(default)]
        pub avatar_filename: Option<String>,
        pub created_at: i64,
        pub used_at: Option<i64>,
        #[serde(default)]
        pub like_count: usize,
    }
}

pub mod leaderboard {
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
    pub struct LeaderboardEntry {
        pub display_name: String,
        #[serde(default)]
        pub avatar_url: Option<String>,
        pub like_count: usize,
    }
}

/// WebSocket presence messages shared by the backend and browser.
pub mod presence {
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
    #[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
    pub enum PresenceMsg {
        Count {
            online_count: usize,
        },
        Presence {
            campaign_id: String,
            ornament_number: i16,
            online: bool,
            #[serde(default)]
            filling: bool,
            online_count: usize,
        },
    }
}

#[cfg(test)]
mod campaign_phase_tests {
    use super::campaigns::CampaignPhase;
    use super::greetings::GreetingsResponse;

    #[test]
    fn campaign_phases_serialize_with_stable_snake_case_names() {
        assert_eq!(
            serde_json::to_string(&CampaignPhase::Writing).unwrap(),
            "\"writing\""
        );
        assert_eq!(
            serde_json::to_string(&CampaignPhase::Voting).unwrap(),
            "\"voting\""
        );
        assert_eq!(
            serde_json::to_string(&CampaignPhase::Presentation).unwrap(),
            "\"presentation\""
        );
    }

    #[test]
    fn campaign_phase_order_and_labels_are_canonical() {
        assert!(CampaignPhase::Writing < CampaignPhase::Voting);
        assert!(CampaignPhase::Voting < CampaignPhase::Presentation);
        assert_eq!(CampaignPhase::Writing.label(), "Сбор");
        assert_eq!(CampaignPhase::Voting.label(), "Голосование");
        assert_eq!(CampaignPhase::Presentation.label(), "Презентация");
        assert_eq!(
            CampaignPhase::Writing.stage_label(),
            "ЭТАП 1 ИЗ 3 · WRITING"
        );
        assert_eq!(CampaignPhase::Voting.stage_label(), "ЭТАП 2 ИЗ 3 · VOTING");
        assert_eq!(
            CampaignPhase::Presentation.stage_label(),
            "ЭТАП 3 ИЗ 3 · PRESENTATION"
        );
    }

    #[test]
    fn campaign_phase_next_is_forward_only() {
        assert_eq!(CampaignPhase::Writing.next(), Some(CampaignPhase::Voting));
        assert_eq!(
            CampaignPhase::Voting.next(),
            Some(CampaignPhase::Presentation)
        );
        assert_eq!(CampaignPhase::Presentation.next(), None);
    }

    #[test]
    fn greetings_projection_carries_its_phase_without_mixing_dtos() {
        let response = GreetingsResponse::Voting { items: Vec::new() };
        assert_eq!(response.phase(), CampaignPhase::Voting);
        let json = serde_json::to_value(response).unwrap();
        assert_eq!(json["phase"], "voting");
        assert!(json["items"].as_array().unwrap().is_empty());
    }

    #[test]
    fn voting_greeting_serialization_never_exposes_author_or_result_fields() {
        use super::greetings::{GreetingsResponse, VotingGreeting};

        let value = serde_json::to_value(GreetingsResponse::Voting {
            items: vec![VotingGreeting {
                id: "public-id".into(),
                ornament_number: 1,
                message: "Anonymous greeting".into(),
                liked_by_me: true,
                is_mine: false,
                can_like: true,
            }],
        })
        .unwrap();
        let item = &value["items"][0];

        assert_eq!(value["phase"], "voting");
        assert_eq!(item["id"], "public-id");
        assert_eq!(item["message"], "Anonymous greeting");
        for forbidden in [
            "author",
            "display_name",
            "surname",
            "first_name",
            "avatar_url",
            "participant_id",
            "submitted_at",
            "like_count",
            "likes_count",
        ] {
            assert!(
                item.get(forbidden).is_none(),
                "unexpected field: {forbidden}"
            );
        }
    }

    #[test]
    fn activity_author_metadata_cannot_be_joined_to_voting_cards_by_dto_fields() {
        use super::greetings::{GreetingActivity, GreetingAuthor, VotingGreeting};

        let voting = serde_json::to_value(VotingGreeting {
            id: "opaque-greeting-id".into(),
            ornament_number: 2,
            message: "Anonymous greeting".into(),
            liked_by_me: false,
            is_mine: false,
            can_like: true,
        })
        .unwrap();
        let activity = serde_json::to_value(GreetingActivity {
            participant_number: 7,
            author: GreetingAuthor {
                display_name: "Иванов Иван".into(),
                surname: "Иванов".into(),
                first_name: "Иван".into(),
                avatar_url: None,
            },
            submitted_at: 1_700_000_000,
        })
        .unwrap();

        let voting_fields = voting.as_object().unwrap();
        let activity_fields = activity.as_object().unwrap();
        for field in voting_fields.keys() {
            assert!(
                !activity_fields.contains_key(field),
                "field {field} would create a join between anonymous cards and authors"
            );
        }
    }

    #[test]
    fn unknown_database_phase_is_not_silently_coerced() {
        assert_eq!(
            CampaignPhase::parse("writing"),
            Some(CampaignPhase::Writing)
        );
        assert_eq!(CampaignPhase::parse("unknown"), None);
    }
}
