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

    #[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
    pub struct WritingGreeting {
        pub id: String,
        pub ornament_number: i16,
        pub is_mine: bool,
        pub message: String,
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

    #[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
    pub struct LikeResponse {
        pub liked: bool,
        #[serde(default, skip_serializing_if = "is_zero")]
        pub like_count: usize,
    }
}

pub mod campaigns {
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
    pub struct CampaignSummary {
        pub participant_count: usize,
        pub submitted_count: usize,
        #[serde(default)]
        pub campaign_name: String,
    }

    #[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
    pub struct CampaignAdminItem {
        pub id: String,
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
}

pub mod invitations {
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
    pub struct CreatedInvitation {
        pub ornament_number: i16,
        pub token: String,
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
