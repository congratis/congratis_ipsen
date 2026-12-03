//! Глобальное состояние приложения (`AppState`) и типы соединений.

use crate::models::{CampaignAdminItem, InvitationLink, LeaderboardEntry, Participant};
use crate::prelude::*;
use crate::presentation::{resolve, Clock, Cursor, Playback};
use congratis_api_types::greetings::{ActivityFeed, GreetingActivity, GreetingsResponse};
use std::cell::Cell;
use std::collections::HashSet;

macro_rules! session_state {
    ($name:ident { $($field:ident : $ty:ty = $init:expr),* $(,)? }) => {
        #[derive(Clone)]
        pub(crate) struct $name {
            $(pub(crate) $field: Mutable<$ty>),*
        }
        impl $name {
            pub(crate) fn new() -> Self {
                Self { $($field: Mutable::new($init)),* }
            }
            pub(crate) fn reset_for_session(&self) {
                $(self.$field.set($init);)*
            }
        }
    };
}

/// Презентация и фоновая музыка.
#[derive(Clone)]
pub(crate) struct PresentationState {
    pub(crate) active: Mutable<bool>,

    /// Invalidates delayed audio-playback results after explicit presentation actions.
    pub(crate) pause_revision: Rc<Cell<u64>>,
    /// Единый источник истины для часов презентации.
    pub(crate) playback: Mutable<Playback>,
    pub(crate) timer_task_started: Rc<Cell<bool>>,
    pub(crate) music_muted: Mutable<bool>,
    pub(crate) music_playing: Mutable<bool>,
    pub(crate) music_volume: Mutable<f64>,
    pub(crate) audio: Mutable<Option<HtmlAudioElement>>,
}
impl PresentationState {
    pub(crate) fn bump_pause_revision(&self) {
        self.pause_revision
            .set(self.pause_revision.get().wrapping_add(1));
    }

    /// Орнамент подсвечивается только во время активной презентации.
    pub(crate) fn ornament_signal(
        &self,
        greetings: &Mutable<Vec<Greeting>>,
    ) -> impl futures_signals::signal::Signal<Item = Option<i16>> + 'static {
        let active = self.active.clone();
        let playback = self.playback.clone();
        let greetings = greetings.clone();
        map_ref! {
            let active = active.signal(),
            let playback = playback.signal(),
            let greetings = greetings.signal_cloned() =>
                current_ornament(*active, playback.cursor, greetings)
        }
        .dedupe()
    }

    pub(crate) fn reset_for_session(&self) {
        self.active.set(false);
        self.bump_pause_revision();
        self.playback.set(Playback {
            cursor: Cursor::End,
            clock: Clock::Idle,
        });
        self.music_playing.set(false);
    }

    pub(crate) fn new() -> Self {
        Self {
            active: Mutable::new(false),
            playback: Mutable::new(Playback {
                cursor: Cursor::End,
                clock: Clock::Idle,
            }),
            pause_revision: Rc::new(Cell::new(0)),
            timer_task_started: Rc::new(Cell::new(false)),
            music_muted: Mutable::new(false),
            music_playing: Mutable::new(false),
            music_volume: Mutable::new(0.65),
            audio: Mutable::new(None),
        }
    }
}

/// Возвращает орнамент текущего слайда только при активной презентации.
pub(crate) fn current_ornament(
    active: bool,
    cursor: Cursor,
    greetings: &[Greeting],
) -> Option<i16> {
    if !active {
        return None;
    }

    match resolve(greetings, cursor) {
        Cursor::Greeting(number) => Some(number),
        Cursor::End => None,
    }
}

// Форма поздравления участника.
session_state!(SubmissionState {
    name: String = String::new(),
    first_name: String = String::new(),
    avatar_data_url: Option<String> = None,
    message: String = String::new(),
    submitting: bool = false,
    open: bool = false,
});

/// Типизированные разделы выбранной кампании.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum AdminTab {
    #[default]
    Participants,
    Invitations,
    PhaseOverview,
    Leaderboard,
    Settings,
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

/// Состояние удалённой загрузки: первичная загрузка, данные или ошибка.
#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) enum Remote<T> {
    #[default]
    Loading,
    Ready {
        data: T,
        stale_error: Option<String>,
    },
    Failed(String),
}

impl<T> Remote<T> {
    pub(crate) fn data(&self) -> Option<&T> {
        match self {
            Self::Ready { data, .. } => Some(data),
            _ => None,
        }
    }

    pub(crate) fn update(&mut self, f: impl FnOnce(&mut T)) {
        if let Self::Ready { data, .. } = self {
            f(data);
        }
    }

    /// Preserve the last successful snapshot while recording a refresh error.
    pub(crate) fn with_error(self, error: String) -> Self {
        match self {
            Self::Ready { data, .. } => Self::Ready {
                data,
                stale_error: Some(error),
            },
            _ => Self::Failed(error),
        }
    }
}

// Данные формы входа администратора.
session_state!(LoginForm {
    admin_name: String = String::new(),
    admin_password: String = String::new(),
    logging_in: bool = false,
});

// Данные формы создания кампании.
session_state!(CampaignForm {
    campaign_name: String = String::new(),
    campaign_size: i16 = 20,
    campaign_creating: bool = false,
});

/// Данные кампаний и независимые формы админки.
#[derive(Clone)]
pub(crate) struct AdminState {
    pub(crate) campaigns: Mutable<Remote<Vec<CampaignAdminItem>>>,
    pub(crate) selected_campaign: Mutable<Option<CampaignAdminItem>>,
    pub(crate) campaign_participants: Mutable<Remote<Vec<Participant>>>,
    pub(crate) campaign_invite_count: Mutable<String>,
    pub(crate) participant_filter: Mutable<ParticipantFilter>,
    pub(crate) login: LoginForm,
    pub(crate) campaign_form: CampaignForm,
    pub(crate) invite_url: Mutable<String>,
    pub(crate) invite_urls: Mutable<Vec<InvitationLink>>,
}
impl AdminState {
    pub(crate) fn reset_for_session(&self) {
        self.campaigns.set(Remote::Loading);
        self.selected_campaign.set(None);
        self.campaign_participants.set(Remote::Loading);
        self.campaign_invite_count.set("5".into());
        self.participant_filter.set(ParticipantFilter::All);
        self.login.reset_for_session();
        self.campaign_form.reset_for_session();
        self.invite_url.set(String::new());
        self.invite_urls.set(Vec::new());
    }

    pub(crate) fn new() -> Self {
        Self {
            campaigns: Mutable::new(Remote::Loading),
            selected_campaign: Mutable::new(None),
            campaign_participants: Mutable::new(Remote::Loading),
            campaign_invite_count: Mutable::new("5".into()),
            participant_filter: Mutable::new(ParticipantFilter::All),
            login: LoginForm::new(),
            campaign_form: CampaignForm::new(),
            invite_url: Mutable::new(String::new()),
            invite_urls: Mutable::new(Vec::new()),
        }
    }
}

/// Соединения реального времени (SSE, presence) и счётчик онлайна.
#[derive(Clone)]
pub(crate) struct RealtimeState {
    pub(crate) sse_connection: Rc<RefCell<Option<crate::realtime::sse::Subscription>>>,
    pub(crate) presence_connection:
        Rc<RefCell<Option<crate::realtime::presence::PresenceConnection>>>,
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
    /// Safe author-only activity snapshot, independent of the current greeting phase.
    pub(crate) activity: Mutable<Vec<GreetingActivity>>,
    /// Authoritative phase-specific API projection; kept typed until a phase view consumes it.
    pub(crate) greetings_projection: Mutable<Option<GreetingsResponse>>,
    pub(crate) pending_likes: Mutable<HashSet<i16>>,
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
            activity: Mutable::new(Vec::new()),
            greetings_projection: Mutable::new(None),
            pending_likes: Mutable::new(HashSet::new()),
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
    #[test]
    fn remote_helpers_read_and_mutate_ready_data_without_replacing_snapshot() {
        let mut remote = super::Remote::Ready {
            data: vec![1, 2],
            stale_error: None,
        };

        assert_eq!(remote.data(), Some(&vec![1, 2]));
        remote.update(|items| items.push(3));
        assert_eq!(remote.data(), Some(&vec![1, 2, 3]));

        let failed = remote.with_error("refresh failed".into());
        assert_eq!(
            failed,
            super::Remote::Ready {
                data: vec![1, 2, 3],
                stale_error: Some("refresh failed".into()),
            }
        );
        assert_eq!(
            super::Remote::<Vec<u8>>::Loading.with_error("initial load failed".into()),
            super::Remote::Failed("initial load failed".into())
        );
    }

    use super::{current_ornament, SubmissionState};
    use crate::prelude::Greeting;
    use crate::presentation::Cursor;

    fn greeting(ornament_number: i16) -> Greeting {
        Greeting {
            id: format!("test-greeting-{ornament_number}"),
            ornament_number,
            display_name: "Guest".into(),
            surname: String::new(),
            first_name: String::new(),
            avatar_url: None,
            message: "Hello".into(),
            like_count: 0,
            liked_by_me: false,
            is_mine: false,
            can_like: false,
        }
    }

    #[test]
    fn ornament_highlight_tracks_cursor_identity_not_list_position() {
        let greetings = [greeting(7), greeting(8)];
        assert_eq!(
            current_ornament(false, Cursor::Greeting(7), &greetings),
            None
        );
        assert_eq!(
            current_ornament(true, Cursor::Greeting(7), &greetings),
            Some(7)
        );
        assert_eq!(
            current_ornament(true, Cursor::Greeting(8), &greetings),
            Some(8)
        );
        assert_eq!(current_ornament(true, Cursor::End, &greetings), None);
        assert_eq!(
            current_ornament(true, Cursor::Greeting(9), &greetings),
            None
        );
        assert_eq!(current_ornament(true, Cursor::Greeting(7), &[]), None);
    }

    #[test]
    fn missing_ornament_cursor_highlights_the_resolved_greeting() {
        let greetings = [greeting(8), greeting(11)];
        assert_eq!(
            current_ornament(true, Cursor::Greeting(7), &greetings),
            Some(8)
        );
    }

    #[test]
    fn ornament_highlight_survives_insertions_before_current_greeting() {
        let mut greetings = vec![greeting(7), greeting(8)];
        let cursor = Cursor::Greeting(8);

        greetings.insert(0, greeting(3));

        assert_eq!(current_ornament(true, cursor, &greetings), Some(8));
    }

    #[test]
    fn session_reset_closes_submission_dialog_and_clears_form() {
        let form = SubmissionState::new();
        let open = form.open.clone();
        let message = form.message.clone();
        form.open.set(true);
        form.message.set("draft".into());

        form.reset_for_session();

        assert!(!open.get());
        assert!(message.get_cloned().is_empty());
    }

    #[test]
    fn admin_form_reset_preserves_mutable_handles() {
        let login = super::LoginForm::new();
        let login_name = login.admin_name.clone();
        login_name.set("admin".into());
        login.reset_for_session();
        assert!(login.admin_name.get_cloned().is_empty());

        let campaign = super::CampaignForm::new();
        let size = campaign.campaign_size.clone();
        size.set(42);
        campaign.reset_for_session();
        assert_eq!(size.get(), 20);
    }
}
