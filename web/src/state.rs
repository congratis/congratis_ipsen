//! Глобальное состояние приложения (`AppState`) и типы соединений.

use crate::api::ApiError;
use crate::models::{CampaignAdminItem, InvitationLink, LeaderboardEntry, Participant};
use crate::prelude::*;

pub(crate) struct PresenceConnection {
    pub(crate) socket: WebSocket,
    pub(crate) _message_handler: Closure<dyn FnMut(MessageEvent)>,
    pub(crate) _close_handler: Closure<dyn FnMut(web_sys::Event)>,
}

/// RAII-обёртка над browser timeout: отменяет таймер при уничтожении.
pub(crate) struct Timer(i32);

impl Timer {
    pub(crate) fn new(id: i32) -> Self {
        Self(id)
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        if let Some(window) = web_sys::window() {
            window.clear_timeout_with_handle(self.0);
        }
    }
}

/// Презентация и фоновая музыка.
#[derive(Clone)]
pub(crate) struct PresentationState {
    pub(crate) active: Mutable<bool>,
    pub(crate) index: Mutable<usize>,
    pub(crate) paused: Mutable<bool>,
    pub(crate) timer_task_started: Mutable<bool>,
    pub(crate) music_muted: Mutable<bool>,
    pub(crate) music_playing: Mutable<bool>,
    pub(crate) music_volume: Mutable<f64>,
    pub(crate) audio: Mutable<Option<HtmlAudioElement>>,
}
impl PresentationState {
    /// Орнамент всегда выводится из индекса и актуального списка поздравлений.
    pub(crate) fn ornament_signal(&self, greetings: &Mutable<Vec<Greeting>>) -> impl futures_signals::signal::Signal<Item = Option<i16>> {
        map_ref! {
            let index = self.index.signal(),
            let greetings = greetings.signal_cloned() =>
                greetings.get(*index).map(|greeting| greeting.ornament_number)
        }
    }

    pub(crate) fn reset_for_session(&self) {
        self.active.set(false);
        self.paused.set(false);
        self.index.set(0);
        self.music_playing.set(false);
    }

    pub(crate) fn new() -> Self {
        Self {
            active: Mutable::new(false),
            index: Mutable::new(0),
            paused: Mutable::new(false),
            timer_task_started: Mutable::new(false),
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
    /// Диалог открыт. Узел диалога принадлежит `child_signal`, а не императивному коду.
    pub(crate) open: Mutable<bool>,
}
impl SubmissionState {
    pub(crate) fn reset_for_session(&self) {
        self.name.set(String::new());
        self.first_name.set(String::new());
        self.avatar_data_url.set(None);
        self.message.set(String::new());
        self.submitting.set(false);
        self.open.set(false);
    }

    pub(crate) fn new() -> Self {
        Self {
            name: Mutable::new(String::new()),
            first_name: Mutable::new(String::new()),
            avatar_data_url: Mutable::new(None),
            message: Mutable::new(String::new()),
            submitting: Mutable::new(false),
            open: Mutable::new(false),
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
    pub(crate) const fn index(self) -> usize {
        match self {
            Self::Participants => 0,
            Self::Invitations => 1,
            Self::Leaderboard => 2,
            Self::Settings => 3,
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

/// Состояние ошибки удалённой загрузки и управления её видимостью.
#[derive(Clone)]
pub(crate) struct RemoteError {
    pub(crate) message: Mutable<Option<String>>,
    pub(crate) hidden: Mutable<bool>,
}

impl RemoteError {
    pub(crate) fn new() -> Self {
        Self {
            message: Mutable::new(None),
            hidden: Mutable::new(false),
        }
    }

    pub(crate) fn clear(&self) {
        self.message.set_neq(None);
        self.hidden.set_neq(false);
    }

    pub(crate) fn fail(&self, error: &ApiError) {
        self.message.set(Some(error.to_string()));
        self.hidden.set_neq(false);
    }
}

/// Вход и управление кампаниями в админке.
#[derive(Clone)]
pub(crate) struct AdminState {
    pub(crate) campaigns: Mutable<Option<Vec<CampaignAdminItem>>>,
    pub(crate) campaigns_error: RemoteError,
    pub(crate) selected_campaign: Mutable<Option<CampaignAdminItem>>,
    pub(crate) campaign_participants: Mutable<Option<Vec<Participant>>>,
    pub(crate) participants_error: RemoteError,
    pub(crate) campaign_invite_count: Mutable<String>,
    pub(crate) participant_filter: Mutable<ParticipantFilter>,
    pub(crate) campaign_name: Mutable<String>,
    pub(crate) campaign_size: Mutable<i16>,
    pub(crate) campaign_creating: Mutable<bool>,
    pub(crate) admin_name: Mutable<String>,
    pub(crate) admin_password: Mutable<String>,
    pub(crate) invite_url: Mutable<String>,
    pub(crate) invite_urls: Mutable<Vec<InvitationLink>>,
    pub(crate) logging_in: Mutable<bool>,
}
impl AdminState {
    pub(crate) fn reset_for_session(&self) {
        self.campaigns.set(None);
        self.campaigns_error.clear();
        self.selected_campaign.set(None);
        self.campaign_participants.set(None);
        self.participants_error.clear();
        self.campaign_invite_count.set("5".into());
        self.participant_filter.set(ParticipantFilter::All);
        self.campaign_name.set(String::new());
        self.campaign_size.set(20);
        self.campaign_creating.set(false);
        self.admin_name.set(String::new());
        self.admin_password.set(String::new());
        self.invite_url.set(String::new());
        self.invite_urls.set(Vec::new());
        self.logging_in.set(false);
    }

    pub(crate) fn new() -> Self {
        Self {
            campaigns: Mutable::new(None),
            campaigns_error: RemoteError::new(),
            selected_campaign: Mutable::new(None),
            campaign_participants: Mutable::new(None),
            participants_error: RemoteError::new(),
            campaign_invite_count: Mutable::new("5".into()),
            participant_filter: Mutable::new(ParticipantFilter::All),
            campaign_name: Mutable::new(String::new()),
            campaign_size: Mutable::new(20),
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
    pub(crate) sse_connection: Rc<RefCell<Option<crate::realtime::sse::Subscription>>>,
    pub(crate) presence_connection: Rc<RefCell<Option<PresenceConnection>>>,
    pub(crate) online_count: Mutable<usize>,
    pub(crate) presence_activity_at: Rc<RefCell<f64>>,
}
impl RealtimeState {
    pub(crate) fn reset_for_session(&self) {
        self.online_count.set(0);
        *self.presence_activity_at.borrow_mut() = 0.0;
    }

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

#[cfg(test)]
mod tests {
    use super::SubmissionState;

    #[test]
    fn session_reset_closes_submission_dialog_and_clears_form() {
        let form = SubmissionState::new();
        form.open.set(true);
        form.message.set("draft".into());

        form.reset_for_session();

        assert!(!form.open.get());
        assert!(form.message.get_cloned().is_empty());
    }
}
