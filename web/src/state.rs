//! Глобальное состояние приложения (`AppState`) и типы соединений.

use crate::models::{CampaignAdminItem, InvitationLink, LeaderboardEntry, Participant};
use crate::prelude::*;

type EventSourceHandler = (&'static str, Closure<dyn FnMut(web_sys::Event)>);

pub(crate) struct EventSourceConnection {
    pub(crate) source: EventSource,
    pub(crate) handlers: Vec<EventSourceHandler>,
}

pub(crate) struct PresenceConnection {
    pub(crate) socket: WebSocket,
    pub(crate) _message_handler: Closure<dyn FnMut(MessageEvent)>,
    pub(crate) _close_handler: Closure<dyn FnMut(web_sys::Event)>,
}

/// Презентация и фоновая музыка.
#[derive(Clone)]
pub(crate) struct PresentationState {
    pub(crate) active: Mutable<bool>,
    pub(crate) index: Mutable<usize>,
    pub(crate) ornament: Mutable<Option<i16>>,
    pub(crate) paused: Mutable<bool>,
    pub(crate) timeout: Rc<RefCell<Option<i32>>>,
    pub(crate) music_muted: Mutable<bool>,
    pub(crate) music_playing: Mutable<bool>,
    pub(crate) music_volume: Mutable<f64>,
    pub(crate) audio: Mutable<Option<HtmlAudioElement>>,
}
impl PresentationState {
    pub(crate) fn new() -> Self {
        Self {
            active: Mutable::new(false),
            index: Mutable::new(0),
            ornament: Mutable::new(None),
            paused: Mutable::new(false),
            timeout: Rc::new(RefCell::new(None)),
            music_muted: Mutable::new(false),
            music_playing: Mutable::new(false),
            music_volume: Mutable::new(0.65),
            audio: Mutable::new(None),
        }
    }
}

/// Форма поздравления участника.
#[derive(Clone)]
pub(crate) struct SubmissionState {
    pub(crate) name: Mutable<String>,
    pub(crate) first_name: Mutable<String>,
    pub(crate) avatar_data_url: Mutable<Option<String>>,
    pub(crate) message: Mutable<String>,
    pub(crate) submitting: Mutable<bool>,
}
impl SubmissionState {
    pub(crate) fn new() -> Self {
        Self {
            name: Mutable::new(String::new()),
            first_name: Mutable::new(String::new()),
            avatar_data_url: Mutable::new(None),
            message: Mutable::new(String::new()),
            submitting: Mutable::new(false),
        }
    }
}

/// Типизированные разделы выбранной кампании.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum AdminTab {
    #[default]
    Participants,
    Invitations,
    Leaderboard,
    Settings,
}

impl AdminTab {
    pub(crate) const ALL: [Self; 4] = [
        Self::Participants,
        Self::Invitations,
        Self::Leaderboard,
        Self::Settings,
    ];

    pub(crate) const fn id(self) -> &'static str {
        match self {
            Self::Participants => "participants",
            Self::Invitations => "invitations",
            Self::Leaderboard => "leaderboard",
            Self::Settings => "settings",
        }
    }

    pub(crate) const fn next(self) -> Self {
        match self {
            Self::Participants => Self::Invitations,
            Self::Invitations => Self::Leaderboard,
            Self::Leaderboard => Self::Settings,
            Self::Settings => Self::Participants,
        }
    }

    pub(crate) const fn previous(self) -> Self {
        match self {
            Self::Participants => Self::Settings,
            Self::Invitations => Self::Participants,
            Self::Leaderboard => Self::Invitations,
            Self::Settings => Self::Leaderboard,
        }
    }
}

/// Группа участников в таблице админки.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ParticipantFilter {
    #[default]
    All,
    Submitted,
    Filling,
    Waiting,
    Revoked,
}

/// Вход и управление кампаниями в админке.
#[derive(Clone)]
pub(crate) struct AdminState {
    pub(crate) campaigns: Mutable<Option<Vec<CampaignAdminItem>>>,
    pub(crate) campaigns_error: Mutable<Option<String>>,
    pub(crate) campaigns_error_hidden: Mutable<bool>,
    pub(crate) selected_campaign: Mutable<Option<CampaignAdminItem>>,
    pub(crate) campaign_participants: Mutable<Option<Vec<Participant>>>,
    pub(crate) participants_error: Mutable<Option<String>>,
    pub(crate) participants_error_hidden: Mutable<bool>,
    pub(crate) campaign_invite_count: Mutable<String>,
    pub(crate) participant_filter: Mutable<ParticipantFilter>,
    pub(crate) campaign_name: Mutable<String>,
    pub(crate) campaign_size: Mutable<String>,
    pub(crate) campaign_creating: Mutable<bool>,
    pub(crate) admin_name: Mutable<String>,
    pub(crate) admin_password: Mutable<String>,
    pub(crate) invite_url: Mutable<String>,
    pub(crate) invite_urls: Mutable<Vec<InvitationLink>>,
    pub(crate) logging_in: Mutable<bool>,
}
impl AdminState {
    pub(crate) fn new() -> Self {
        Self {
            campaigns: Mutable::new(None),
            campaigns_error: Mutable::new(None),
            campaigns_error_hidden: Mutable::new(false),
            selected_campaign: Mutable::new(None),
            campaign_participants: Mutable::new(None),
            participants_error: Mutable::new(None),
            participants_error_hidden: Mutable::new(false),
            campaign_invite_count: Mutable::new("5".into()),
            participant_filter: Mutable::new(ParticipantFilter::All),
            campaign_name: Mutable::new(String::new()),
            campaign_size: Mutable::new("20".into()),
            campaign_creating: Mutable::new(false),
            admin_name: Mutable::new(String::new()),
            admin_password: Mutable::new(String::new()),
            invite_url: Mutable::new(String::new()),
            invite_urls: Mutable::new(Vec::new()),
            logging_in: Mutable::new(false),
        }
    }
}

/// Соединения реального времени (SSE, presence) и счётчик онлайна.
#[derive(Clone)]
pub(crate) struct RealtimeState {
    pub(crate) sse_connection: Rc<RefCell<Option<EventSourceConnection>>>,
    pub(crate) presence_connection: Rc<RefCell<Option<PresenceConnection>>>,
    pub(crate) online_count: Mutable<usize>,
    pub(crate) presence_activity_at: Rc<RefCell<f64>>,
}
impl RealtimeState {
    pub(crate) fn new() -> Self {
        Self {
            sse_connection: Rc::new(RefCell::new(None)),
            presence_connection: Rc::new(RefCell::new(None)),
            online_count: Mutable::new(0),
            presence_activity_at: Rc::new(RefCell::new(0.0)),
        }
    }
}

#[derive(Clone)]
pub(crate) struct AppState {
    pub(crate) user: Mutable<Option<User>>,
    pub(crate) auth_ready: Mutable<bool>,
    pub(crate) exchanging: Mutable<bool>,
    pub(crate) greetings: Mutable<Vec<Greeting>>,
    pub(crate) leaderboard: Mutable<Vec<LeaderboardEntry>>,
    pub(crate) campaign_title: Mutable<String>,
    pub(crate) campaign_count: Mutable<usize>,
    pub(crate) submitted_count: Mutable<usize>,
    pub(crate) selected: Mutable<Option<Greeting>>,
    pub(crate) presentation: PresentationState,
    pub(crate) submission: SubmissionState,
    pub(crate) admin: AdminState,
    pub(crate) realtime: RealtimeState,
    pub(crate) note: Mutable<String>,
    pub(crate) dialog_return_focus: Mutable<Option<web_sys::HtmlElement>>,
}
impl AppState {
    pub(crate) fn new() -> Self {
        Self {
            user: Mutable::new(None),
            auth_ready: Mutable::new(false),
            exchanging: Mutable::new(false),
            greetings: Mutable::new(Vec::new()),
            leaderboard: Mutable::new(Vec::new()),
            campaign_title: Mutable::new(String::new()),
            campaign_count: Mutable::new(0),
            submitted_count: Mutable::new(0),
            selected: Mutable::new(None),
            presentation: PresentationState::new(),
            submission: SubmissionState::new(),
            admin: AdminState::new(),
            realtime: RealtimeState::new(),
            note: Mutable::new(String::new()),
            dialog_return_focus: Mutable::new(None),
        }
    }
    pub(crate) fn csrf(&self) -> String {
        self.user
            .lock_ref()
            .as_ref()
            .map(|u| u.csrf_token.clone())
            .unwrap_or_default()
    }
}
