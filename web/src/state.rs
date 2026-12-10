//! Глобальное состояние приложения (`AppState`) и типы соединений.

use crate::api::ApiError;
use crate::auth_flow::{logout_cleared_cookie, sign_in_may_have_changed_cookie, ReadOrder};
use crate::ids::{GreetingSlot, RosterSlot};
use crate::models::{
    roster_of, CampaignItemState, CampaignLinks, GreetingItemState, InvitationLink,
    LeaderboardEntry, ParticipantItemState,
};
use crate::prelude::*;
use crate::presentation::{resolve_slots, Clock, Cursor, Playback};
use congratis_api_types::campaigns::CampaignPhase;
use congratis_api_types::greetings::{GreetingActivity, GreetingsResponse};
use futures_signals::signal::{Broadcaster, LocalBoxSignal};
use futures_signals::signal_map::MutableBTreeMap;
use std::collections::HashSet;

/// Сброс `Mutable` к значению из свежесозданного состояния: начальные значения
/// определены только в `new()`, а не повторяются в каждом `reset_for_session`.
pub(crate) trait ResetTo {
    fn reset_to(&self, fresh: &Self);
}

impl<T: Clone> ResetTo for Mutable<T> {
    fn reset_to(&self, fresh: &Self) {
        self.set(fresh.get_cloned());
    }
}

impl<T: Clone> ResetTo for MutableVec<T> {
    fn reset_to(&self, fresh: &Self) {
        self.lock_mut().replace_cloned(fresh.lock_ref().to_vec());
    }
}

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

/// Слоты участников всех поздравлений: одна подписка и один проход на всех потребителей.
pub(crate) type RosterProjection = Broadcaster<LocalBoxSignal<'static, Rc<[RosterSlot]>>>;

/// Следит и за составом списка, и за слотом каждой строки: `update_from` меняет слот
/// на месте (карточка Voting -> слот участника), коллекция об этом не сообщает.
fn roster_projection(greetings: &MutableVec<GreetingItemState>) -> RosterProjection {
    Broadcaster::new(
        greetings
            .signal_vec_cloned()
            .map_signal(|greeting| greeting.slot_signal())
            .to_signal_cloned()
            .map(|slots| {
                slots
                    .into_iter()
                    .filter_map(GreetingSlot::roster)
                    .collect::<Rc<[_]>>()
            })
            .dedupe_cloned()
            .boxed_local(),
    )
}

/// Презентация и фоновая музыка.
#[derive(Clone)]
pub(crate) struct PresentationState {
    /// Единый источник истины для часов презентации.
    pub(crate) playback: Mutable<Playback>,
    pub(crate) audio_listeners: Rc<crate::presentation::PresentationAudioListeners>,
    pub(crate) music_muted: Mutable<bool>,
    pub(crate) music_playing: Mutable<bool>,
    pub(crate) music_volume: Mutable<f64>,
    pub(crate) audio: Mutable<Option<HtmlAudioElement>>,
    pub(crate) audio_play_request: Mutable<Option<crate::presentation::AudioPlayRequest>>,
    /// Узел диалога, принадлежащий текущему presentation view.
    pub(crate) fullscreen_element: Mutable<Option<HtmlElement>>,
    /// Фактическое состояние Fullscreen API, синхронизируемое событием fullscreenchange.
    pub(crate) is_fullscreen: Mutable<bool>,
    /// Одноразовый запрос перенести фокус на заголовок после пересоздания слайда.
    pub(crate) focus_heading_after_insert: Mutable<bool>,
    /// Реактивно отслеживает фокус на текущем заголовке слайда.
    pub(crate) heading_focused: Mutable<bool>,
}
impl PresentationState {
    /// Орнамент подсвечивается только во время активной презентации; слайды Presentation
    /// идут по слотам участников.
    pub(crate) fn ornament_signal(
        &self,
        roster: &RosterProjection,
        active_dialog: &Mutable<Option<ActiveDialog>>,
    ) -> impl futures_signals::signal::Signal<Item = Option<RosterSlot>> + 'static {
        let active_dialog = active_dialog.clone();
        let playback = self.playback.clone();
        map_ref! {
            let active = active_dialog.signal_cloned().map(|dialog| matches!(dialog, Some(ActiveDialog::Presentation))),
            let playback = playback.signal(),
            let slots = roster.signal_cloned() =>
                current_ornament_slots(*active, playback.cursor, slots)
        }
        .dedupe()
    }

    pub(crate) fn reset_for_session(&self) {
        // Исчерпывающая деструктуризация: новое поле без решения о сбросе не скомпилируется.
        let Self {
            playback,
            audio_listeners,
            // Пользовательские настройки звука переживают смену сессии.
            music_muted: _,
            music_volume: _,
            music_playing,
            audio,
            audio_play_request,
            fullscreen_element,
            is_fullscreen,
            focus_heading_after_insert,
            heading_focused,
        } = self;
        let fresh = Self::new();
        audio_play_request.reset_to(&fresh.audio_play_request);
        if let Some(element) = audio.get_cloned() {
            let _ = element.pause();
        }
        audio_listeners.clear_audio_state_handlers();
        audio.reset_to(&fresh.audio);
        fullscreen_element.reset_to(&fresh.fullscreen_element);
        is_fullscreen.reset_to(&fresh.is_fullscreen);
        focus_heading_after_insert.reset_to(&fresh.focus_heading_after_insert);
        heading_focused.reset_to(&fresh.heading_focused);
        playback.reset_to(&fresh.playback);
        music_playing.reset_to(&fresh.music_playing);
    }

    pub(crate) fn new() -> Self {
        Self {
            playback: Mutable::new(Playback {
                cursor: Cursor::End,
                clock: Clock::Idle,
            }),
            audio_listeners: Rc::new(crate::presentation::PresentationAudioListeners::default()),
            music_muted: Mutable::new(false),
            music_playing: Mutable::new(false),
            music_volume: Mutable::new(0.65),
            audio: Mutable::new(None),
            audio_play_request: Mutable::new(None),
            fullscreen_element: Mutable::new(None),
            is_fullscreen: Mutable::new(false),
            focus_heading_after_insert: Mutable::new(false),
            heading_focused: Mutable::new(false),
        }
    }
}

/// Возвращает орнамент текущего слайда только при активной презентации.
pub(crate) fn current_ornament_slots(
    active: bool,
    cursor: Cursor,
    ornament_slots: &[RosterSlot],
) -> Option<RosterSlot> {
    if !active {
        return None;
    }

    match resolve_slots(ornament_slots, cursor) {
        Cursor::Greeting(number) => Some(number),
        Cursor::End => None,
    }
}

/// DTO-обёртка для чистых тестов и совместимых вызывающих участков.
#[cfg(test)]
pub(crate) fn current_ornament(
    active: bool,
    cursor: Cursor,
    greetings: &[Greeting],
) -> Option<RosterSlot> {
    let ornament_slots = greetings
        .iter()
        .map(|item| RosterSlot::new(item.ornament_number))
        .collect::<Vec<_>>();
    current_ornament_slots(active, cursor, &ornament_slots)
}

// Форма поздравления участника.
session_state!(SubmissionState {
    name: String = String::new(),
    first_name: String = String::new(),
    avatar_data_url: Option<String> = None,
    message: String = String::new(),
    submitting: bool = false,
    notice: String = String::new(),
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

    #[cfg(test)]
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

/// Realtime presence is kept outside server snapshots so frequent updates do not rebuild
/// the campaign list or overwrite authoritative campaign data.
#[derive(Clone)]
pub(crate) struct AdminPresence {
    pub(crate) campaign_online: MutableBTreeMap<String, usize>,
}

impl AdminPresence {
    pub(crate) fn reset_for_session(&self) {
        self.campaign_online.lock_mut().clear();
    }

    pub(crate) fn new() -> Self {
        Self {
            campaign_online: MutableBTreeMap::new(),
        }
    }
}

/// Lifecycle of the current non-interruptible phase mutation.
#[derive(Clone)]
pub(crate) enum PhaseOp {
    Idle,
    InFlight { campaign_id: String, ticket: Rc<()> },
    TimedOut { campaign_id: String, ticket: Rc<()> },
}

impl PhaseOp {
    fn belongs_to(&self, campaign_id: &str, ticket: &Rc<()>) -> bool {
        match self {
            Self::InFlight {
                campaign_id: current,
                ticket: current_ticket,
            }
            | Self::TimedOut {
                campaign_id: current,
                ticket: current_ticket,
            } => current == campaign_id && Rc::ptr_eq(current_ticket, ticket),
            Self::Idle => false,
        }
    }
}

/// Timeout task uses only the operation signal, not the AppState aggregate.
pub(crate) fn mark_phase_timed_out(
    operation: &Mutable<PhaseOp>,
    campaign_id: &str,
    ticket: &Rc<()>,
) -> bool {
    if !operation.get_cloned().belongs_to(campaign_id, ticket) {
        return false;
    }
    operation.set(PhaseOp::TimedOut {
        campaign_id: campaign_id.to_owned(),
        ticket: ticket.clone(),
    });
    true
}

/// Данные кампаний и независимые формы админки.
#[derive(Clone)]
pub(crate) struct AdminState {
    /// Explicit lifecycle of the current phase mutation.
    pub(crate) phase_op: Mutable<PhaseOp>,
    /// The current operation owns only its cancellable client-side timeout.
    pub(crate) phase_timeout_tasks: crate::util::TaskScope,
    pub(crate) campaigns: MutableVec<CampaignItemState>,
    pub(crate) campaigns_status: Mutable<Remote<()>>,
    pub(crate) selected_id: Mutable<Option<String>>,
    pub(crate) campaign_participants: MutableVec<ParticipantItemState>,
    pub(crate) campaign_participants_status: Mutable<Remote<()>>,
    pub(crate) presence: AdminPresence,
    /// Страница «Ссылки»: постоянные ссылки и активность участников.
    pub(crate) campaign_links: Mutable<Remote<CampaignLinks>>,
    /// Explicit refresh input shared by selection-driven admin data loaders.
    pub(crate) selection_refresh: Mutable<()>,
    pub(crate) campaign_invite_count: Mutable<String>,
    pub(crate) participant_filter: Mutable<ParticipantFilter>,
    pub(crate) login: LoginForm,
    pub(crate) campaign_form: CampaignForm,
    pub(crate) invite_url: Mutable<String>,
    pub(crate) invite_urls: Mutable<Vec<InvitationLink>>,
}
impl AdminState {
    pub(crate) fn phase_is_busy(&self) -> bool {
        matches!(self.phase_op.get_cloned(), PhaseOp::InFlight { .. })
    }

    pub(crate) fn begin_phase(&self, campaign_id: &str) -> Option<Rc<()>> {
        if self.phase_is_busy() {
            return None;
        }
        self.phase_timeout_tasks.cancel_all();
        let ticket = Rc::new(());
        self.phase_op.set(PhaseOp::InFlight {
            campaign_id: campaign_id.to_owned(),
            ticket: ticket.clone(),
        });
        Some(ticket)
    }

    pub(crate) fn phase_is_current(&self, campaign_id: &str, ticket: &Rc<()>) -> bool {
        self.phase_op.get_cloned().belongs_to(campaign_id, ticket)
    }

    pub(crate) fn cancel_phase_timeout(&self) {
        self.phase_timeout_tasks.cancel_all();
    }

    pub(crate) fn finish_phase(&self, campaign_id: &str, ticket: &Rc<()>) -> bool {
        if !self.phase_is_current(campaign_id, ticket) {
            return false;
        }
        self.phase_timeout_tasks.cancel_all();
        self.phase_op.set(PhaseOp::Idle);
        true
    }

    /// Возвращает стабильный дескриптор строки кампании из упорядоченного списка.
    ///
    /// Клонируется только handle `CampaignItemState`, а не данные кампании:
    /// все Mutable-поля остаются общими с элементом в `campaigns`.
    pub(crate) fn campaign_by_id(&self, campaign_id: &str) -> Option<CampaignItemState> {
        self.campaigns
            .lock_ref()
            .iter()
            .find(|campaign| campaign.id == campaign_id)
            .cloned()
    }

    /// Change the selected campaign and reset selection-owned data in one place.
    /// Selecting the already active ID is deliberately a no-op.
    pub(crate) fn select(&self, id: Option<String>) {
        if *self.selected_id.lock_ref() == id {
            return;
        }
        self.campaign_participants.lock_mut().clear();
        self.campaign_participants_status.set(Remote::Loading);
        self.campaign_links.set(Remote::Loading);
        self.selected_id.set(id);
    }

    /// Re-run selection-scoped loaders without changing the selected campaign.
    pub(crate) fn refresh_selection(&self) {
        self.selection_refresh.set(());
    }

    pub(crate) fn reset_for_session(&self) {
        // Исчерпывающая деструктуризация: новое поле без решения о сбросе не скомпилируется.
        let Self {
            phase_op,
            phase_timeout_tasks,
            campaigns,
            campaigns_status,
            selected_id,
            campaign_participants,
            campaign_participants_status,
            presence,
            campaign_links,
            selection_refresh,
            campaign_invite_count,
            participant_filter,
            login,
            campaign_form,
            invite_url,
            invite_urls,
        } = self;
        let fresh = Self::new();
        phase_timeout_tasks.cancel_all();
        phase_op.reset_to(&fresh.phase_op);
        campaigns.lock_mut().clear();
        campaigns_status.reset_to(&fresh.campaigns_status);
        selected_id.reset_to(&fresh.selected_id);
        campaign_participants.lock_mut().clear();
        campaign_participants_status.reset_to(&fresh.campaign_participants_status);
        presence.reset_for_session();
        campaign_links.reset_to(&fresh.campaign_links);
        selection_refresh.reset_to(&fresh.selection_refresh);
        campaign_invite_count.reset_to(&fresh.campaign_invite_count);
        participant_filter.reset_to(&fresh.participant_filter);
        login.reset_for_session();
        campaign_form.reset_for_session();
        invite_url.reset_to(&fresh.invite_url);
        invite_urls.reset_to(&fresh.invite_urls);
    }

    pub(crate) fn new() -> Self {
        Self {
            phase_op: Mutable::new(PhaseOp::Idle),
            phase_timeout_tasks: crate::util::TaskScope::default(),
            campaigns: MutableVec::new(),
            campaigns_status: Mutable::new(Remote::Loading),
            selected_id: Mutable::new(None),
            campaign_participants: MutableVec::new(),
            campaign_participants_status: Mutable::new(Remote::Loading),
            presence: AdminPresence::new(),
            campaign_links: Mutable::new(Remote::Loading),
            selection_refresh: Mutable::new(()),
            campaign_invite_count: Mutable::new("5".into()),
            participant_filter: Mutable::new(ParticipantFilter::All),
            login: LoginForm::new(),
            campaign_form: CampaignForm::new(),
            invite_url: Mutable::new(String::new()),
            invite_urls: Mutable::new(Vec::new()),
        }
    }
}

/// Единственный источник истины для модального слоя участника.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ActiveDialog {
    Greeting(GreetingSlot),
    Submission,
    Presentation,
    Admin(String),
}

/// Стабильная идентичность сессии: сравнима и `Copy`, в отличие от `Rc<Session>` с вложенным `Mutable`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SessionId(u64);

impl SessionId {
    fn next() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Self(NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
    }
}

/// Единственная ячейка, в которой живёт порядок чтений `/api/me` (`ReadOrder`). Сам порядок —
/// значение с чистыми переходами в `auth_flow`; здесь переход лишь записывается. Читают
/// независимо несколько источников (чужое сообщение, собственный POST, выход, зонд SSE),
/// и `map_future` упорядочивает лишь чтения внутри одного конвейера. Чтение, начатое
/// позже, свежее, и ответ более раннего не применяется после него. Ответ судится по
/// *текущему* `Auth` (`auth_flow::judge_cookie_read`). Собственный вход или выход
/// вкладки обесценивает все чтения, начатые до него (`supersede`).
///
/// Ячейка — `Mutable`, поэтому порядок наблюдаем, а запись одна на переход.
#[derive(Clone, Default)]
pub(crate) struct CookieReads(Mutable<ReadOrder>);

impl CookieReads {
    /// Текущее значение порядка (для чистого суждения).
    pub(crate) fn order(&self) -> ReadOrder {
        self.0.get()
    }

    /// Записывает порядок, который вернуло чистое суждение.
    pub(crate) fn replace(&self, order: ReadOrder) {
        self.0.set(order);
    }

    /// Номер чтения, берётся в момент отправки запроса. Команда: каждое обращение
    /// выдаёт новый номер.
    pub(crate) fn begin(&self) -> u64 {
        let (order, ticket) = self.0.get().begin();
        self.0.set(order);
        ticket
    }

    /// Фиксирует ответ чтения `ticket` и сообщает, можно ли его применять. Это команда
    /// (она двигает порядок), а не предикат; о том, что ответ не применяется после более
    /// свежего, см. `ReadOrder::admit`.
    pub(crate) fn commit(&self, ticket: u64, informative: bool) -> bool {
        let (order, admitted) = self.0.get().admit(ticket, informative);
        self.0.set(order);
        admitted
    }

    /// Собственный вход или выход этой вкладки сменил cookie: см. `ReadOrder::supersede`.
    pub(crate) fn supersede(&self) {
        self.0.set(self.0.get().supersede());
    }

    /// Запоминает применённое чтение, у которого есть своё право на применение (конвейер
    /// восстановления, обмен приглашения): более раннее чтение после него уже не пройдёт.
    pub(crate) fn note_applied(&self, ticket: u64, informative: bool) {
        let _ = self.commit(ticket, informative);
    }
}

#[derive(Clone)]
pub(crate) struct Session {
    pub(crate) id: SessionId,
    pub(crate) user: User,
}

impl Session {
    pub(crate) fn new(user: User) -> Self {
        Self {
            id: SessionId::next(),
            user,
        }
    }
}

impl Session {
    /// Compare the identity represented by /api/me with this session.
    pub(crate) fn matches_user(&self, user: &User) -> bool {
        self.user == *user
    }
}

/// Single source of truth for authentication and its in-flight transitions.
#[derive(Clone)]
pub(crate) enum Auth {
    Restoring,
    Exchanging {
        ticket: Rc<()>,
        previous: Option<Rc<Session>>,
        reconcile: bool,
        reconcile_revision: u64,
    },
    Anonymous,
    Authenticated(Rc<Session>),
}

impl Auth {
    pub(crate) fn is_exchanging(&self) -> bool {
        matches!(self, Self::Exchanging { .. })
    }

    /// Единственный источник сессии: активная либо удержанная на время обмена.
    /// Остальные аксессоры выводятся из него, чтобы не разойтись при новом варианте `Auth`.
    fn retained_session(&self) -> Option<&Rc<Session>> {
        match self {
            Self::Authenticated(session) => Some(session),
            Self::Exchanging { previous, .. } => previous.as_ref(),
            Self::Restoring | Self::Anonymous => None,
        }
    }

    /// User whose session remains visible while an invitation exchange is pending.
    pub(crate) fn visible_user(&self) -> Option<&User> {
        self.retained_session().map(|session| &session.user)
    }

    /// Compare transition identity without cloning the Auth payload.
    pub(crate) fn is_same_transition(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Restoring, Self::Restoring) | (Self::Anonymous, Self::Anonymous) => true,
            (Self::Authenticated(start), Self::Authenticated(current)) => start.id == current.id,
            (
                Self::Exchanging { ticket: start, .. },
                Self::Exchanging {
                    ticket: current, ..
                },
            ) => Rc::ptr_eq(start, current),
            _ => false,
        }
    }

    /// The active session, including the previous session retained during exchange.
    pub(crate) fn session(&self) -> Option<Rc<Session>> {
        self.retained_session().cloned()
    }

    pub(crate) fn user(&self) -> Option<User> {
        self.visible_user().cloned()
    }
}

#[derive(Clone)]
pub(crate) struct AppState {
    pub(crate) auth: Mutable<Auth>,
    /// Requests owned by the current authenticated session; reset cancels idempotent work.
    pub(crate) session_tasks: crate::util::TaskScope,
    /// Long-lived application observers and non-idempotent auth POST waiters.
    pub(crate) app_tasks: crate::util::TaskScope,
    pub(crate) greetings: MutableVec<GreetingItemState>,
    /// Производная от `greetings`.
    pub(crate) roster: RosterProjection,
    pub(crate) greetings_status: Mutable<Remote<()>>,
    /// Safe author-only activity snapshot, independent of the current greeting phase.
    pub(crate) activity: MutableVec<GreetingActivity>,
    /// Authoritative phase-specific API projection; kept typed until a phase view consumes it.
    pub(crate) greetings_projection: Mutable<Option<GreetingsResponse>>,
    pub(crate) pending_likes: Mutable<HashSet<GreetingSlot>>,
    /// Shared aggregate; each like control observes one signal instead of rescanning every row.
    pub(crate) likes_used: Mutable<usize>,
    pub(crate) leaderboard: Mutable<Vec<LeaderboardEntry>>,
    pub(crate) campaign_title: Mutable<String>,
    pub(crate) campaign_count: Mutable<usize>,
    pub(crate) submitted_count: Mutable<usize>,
    pub(crate) active_dialog: Mutable<Option<ActiveDialog>>,
    pub(crate) presentation: PresentationState,
    pub(crate) submission: SubmissionState,
    pub(crate) admin: AdminState,
    pub(crate) realtime: crate::realtime::RealtimeState,
    /// Связь с другими вкладками этого браузера: у них общая cookie, значит, общая идентичность.
    pub(crate) tabs: crate::realtime::tabs::TabSync,
    /// Общий порядок чтений `/api/me` для сверки cookie. Переживает сессии: сброс позволил
    /// бы запоздавшему ответу времён прошлой сессии выглядеть новым.
    pub(crate) cookie_reads: CookieReads,
    /// Input survives auth-screen transitions while an invitation exchange is pending.
    pub(crate) invitation_input: Mutable<String>,
    /// Событие «обмен приглашения принят» (счётчик). Растёт только при успешном обмене,
    /// не при восстановлении сессии. Единственный вход для `watch_invitation_accepted`.
    pub(crate) invitation_accepted: Mutable<u64>,
    pub(crate) note: Mutable<String>,
    /// A logout request is in flight: the control is disabled and a second click is ignored.
    pub(crate) logout_pending: Mutable<bool>,
    pub(crate) dialog_return_focus: Mutable<Option<web_sys::HtmlElement>>,
    /// Fallback focus target owned by the currently mounted screen's main view.
    pub(crate) dialog_fallback_focus: Mutable<Option<web_sys::HtmlElement>>,
}
impl AppState {
    pub(crate) fn new() -> Self {
        let greetings = MutableVec::new();
        Self {
            auth: Mutable::new(Auth::Restoring),
            session_tasks: crate::util::TaskScope::default(),
            app_tasks: crate::util::TaskScope::default(),
            roster: roster_projection(&greetings),
            greetings,
            greetings_status: Mutable::new(Remote::Loading),
            activity: MutableVec::new(),
            greetings_projection: Mutable::new(None),
            pending_likes: Mutable::new(HashSet::new()),
            likes_used: Mutable::new(0),
            leaderboard: Mutable::new(Vec::new()),
            campaign_title: Mutable::new(String::new()),
            campaign_count: Mutable::new(0),
            submitted_count: Mutable::new(0),
            active_dialog: Mutable::new(None),
            presentation: PresentationState::new(),
            submission: SubmissionState::new(),
            admin: AdminState::new(),
            realtime: crate::realtime::RealtimeState::new(),
            tabs: crate::realtime::tabs::TabSync::new(),
            cookie_reads: CookieReads::default(),
            invitation_input: Mutable::new(String::new()),
            invitation_accepted: Mutable::new(0),
            note: Mutable::new(String::new()),
            logout_pending: Mutable::new(false),
            dialog_return_focus: Mutable::new(None),
            dialog_fallback_focus: Mutable::new(None),
        }
    }
    /// Синхронный снимок для обработчиков событий: проекция обновляется лишь при опросе.
    pub(crate) fn roster_slots(&self) -> Vec<RosterSlot> {
        roster_of(&self.greetings.lock_ref())
    }

    /// Фаза кампании сейчас; `None` — проекция ещё не загружена. Для обработчиков событий.
    pub(crate) fn phase(&self) -> Option<CampaignPhase> {
        phase_of(&self.greetings_projection.lock_ref())
    }

    /// Единственный реактивный вывод фазы из проекции.
    pub(crate) fn phase_signal(
        &self,
    ) -> impl futures_signals::signal::Signal<Item = Option<CampaignPhase>> + 'static {
        self.greetings_projection.signal_ref(phase_of).dedupe()
    }

    pub(crate) fn voting_signal(
        &self,
    ) -> impl futures_signals::signal::Signal<Item = bool> + 'static {
        self.phase_signal().map(is_voting).dedupe()
    }

    pub(crate) fn current_session(&self) -> Option<Rc<Session>> {
        self.auth.lock_ref().session()
    }

    /// True while there is no session to act on. The session is dropped from `Auth` the
    /// moment it ends, so this is derived from `Auth` and has no state of its own: fields
    /// and buttons are blocked rather than panicking in WASM.
    pub(crate) fn session_ended_signal(
        &self,
    ) -> impl futures_signals::signal::Signal<Item = bool> + 'static {
        self.auth
            .signal_cloned()
            .map(|auth| auth.session().is_none())
    }

    pub(crate) fn authenticated_session(&self) -> Option<Rc<Session>> {
        match self.auth.get_cloned() {
            Auth::Authenticated(session) => Some(session),
            Auth::Restoring | Auth::Exchanging { .. } | Auth::Anonymous => None,
        }
    }

    /// Whether `Auth` is `Authenticated` with this session. Identity is the
    /// `SessionId`: a failed invitation exchange re-wraps the same session in a new `Rc`
    /// (`auth_flow::resolve`), and that is still the same session.
    pub(crate) fn holds_session(&self, session: &Session) -> bool {
        matches!(
            self.auth.get_cloned(),
            Auth::Authenticated(current) if current.id == session.id
        )
    }

    /// Сбрасывает данные, принадлежащие сессии; начальные значения берутся из `new()`.
    /// Задачи, сокеты и SSE-подписка закрываются в `session::reset_session_state` до вызова.
    pub(crate) fn reset_session_data(&self) {
        // Исчерпывающая деструктуризация: новое поле без решения о сбросе не скомпилируется.
        let Self {
            // Auth меняет конечный автомат, который вызвал сброс.
            auth: _,
            // Отменяются раньше всего в `reset_session_state`.
            session_tasks: _,
            // Долгоживущие наблюдатели приложения переживают смену сессии.
            app_tasks: _,
            greetings,
            // Производная проекция: очищается вместе с `greetings`.
            roster: _,
            greetings_status,
            activity,
            greetings_projection,
            pending_likes,
            likes_used,
            leaderboard,
            campaign_title,
            campaign_count,
            submitted_count,
            active_dialog,
            presentation,
            submission,
            admin,
            realtime,
            // Счётчики-токены переживают сессии: сброс позволил бы устаревшему сообщению
            // другой вкладки выглядеть новым.
            tabs: _,
            cookie_reads: _,
            // Invitation input belongs to the application, not an authenticated session.
            invitation_input: _,
            invitation_accepted: _,
            note,
            logout_pending,
            dialog_return_focus,
            dialog_fallback_focus,
        } = self;
        let fresh = Self::new();
        greetings.lock_mut().clear();
        greetings_status.reset_to(&fresh.greetings_status);
        activity.reset_to(&fresh.activity);
        greetings_projection.reset_to(&fresh.greetings_projection);
        pending_likes.reset_to(&fresh.pending_likes);
        likes_used.reset_to(&fresh.likes_used);
        leaderboard.reset_to(&fresh.leaderboard);
        campaign_title.reset_to(&fresh.campaign_title);
        campaign_count.reset_to(&fresh.campaign_count);
        submitted_count.reset_to(&fresh.submitted_count);
        active_dialog.reset_to(&fresh.active_dialog);
        presentation.reset_for_session();
        admin.reset_for_session();
        submission.reset_for_session();
        realtime.reset_for_session();
        logout_pending.reset_to(&fresh.logout_pending);
        dialog_return_focus.reset_to(&fresh.dialog_return_focus);
        dialog_fallback_focus.reset_to(&fresh.dialog_fallback_focus);
        note.reset_to(&fresh.note);
    }

    /// Эта вкладка сама сменила (или могла сменить) cookie браузера: чтения, начатые до
    /// этого, обесцениваются, остальным вкладкам об этом сообщается.
    pub(crate) fn cookie_changed_here(&self) {
        self.cookie_reads.supersede();
        self.tabs.announce();
    }

    /// Завершился POST входа (обмен приглашения, вход админа). Правило «мог ли он сменить
    /// cookie» (`sign_in_may_have_changed_cookie`) живёт здесь один раз: вызывающему
    /// (в том числе view) достаточно передать результат, не помня ни правила, ни порядка.
    pub(crate) fn after_sign_in_post<T>(&self, result: &Result<T, ApiError>) {
        if sign_in_may_have_changed_cookie(result) {
            self.cookie_changed_here();
        }
    }

    /// Завершился POST выхода: у браузера не осталось сессии, что бы ни показывала вкладка.
    pub(crate) fn after_logout_post(&self, result: &Result<(), ApiError>) {
        if logout_cleared_cookie(result) {
            self.cookie_changed_here();
        }
    }

    pub(crate) fn mark_auth_reconcile(&self) {
        let auth = self.auth.get_cloned();
        if let Auth::Exchanging {
            ticket,
            previous,
            reconcile_revision,
            ..
        } = auth
        {
            self.auth.set(Auth::Exchanging {
                ticket,
                previous,
                reconcile: true,
                reconcile_revision: reconcile_revision.saturating_add(1),
            });
        }
    }

    pub(crate) fn csrf(&self) -> String {
        self.current_session()
            .map(|session| session.user.csrf_token.clone())
            .unwrap_or_default()
    }
}

fn phase_of(projection: &Option<GreetingsResponse>) -> Option<CampaignPhase> {
    projection.as_ref().map(GreetingsResponse::phase)
}

/// Единственный предикат Voting для экрана участника; незагруженная проекция — не Voting.
pub(crate) fn is_voting(phase: Option<CampaignPhase>) -> bool {
    phase == Some(CampaignPhase::Voting)
}

#[cfg(test)]
mod reset_tests {
    use super::{AdminState, AppState, ParticipantFilter, PresentationState};
    use crate::ids::RosterSlot;
    use crate::presentation::{Clock, Cursor, Playback};

    #[test]
    fn admin_reset_restores_the_defaults_defined_in_new() {
        let admin = AdminState::new();
        let defaults = AdminState::new();
        admin.campaign_invite_count.set("9".into());
        admin.participant_filter.set(ParticipantFilter::Revoked);
        admin.selected_id.set(Some("campaign".into()));
        admin.invite_url.set("https://example.test".into());
        admin.reset_for_session();
        assert_eq!(
            admin.campaign_invite_count.get_cloned(),
            defaults.campaign_invite_count.get_cloned()
        );
        assert_eq!(admin.participant_filter.get(), ParticipantFilter::All);
        assert_eq!(admin.selected_id.get_cloned(), None);
        assert!(admin.invite_url.get_cloned().is_empty());
    }

    #[test]
    fn session_data_reset_preserves_application_owned_invitation_input() {
        let state = AppState::new();
        state
            .invitation_input
            .set("https://example.test/#invite=token".into());

        state.reset_session_data();

        assert_eq!(
            state.invitation_input.get_cloned(),
            "https://example.test/#invite=token"
        );
    }

    #[test]
    fn presentation_reset_restores_playback_but_keeps_sound_preferences() {
        let presentation = PresentationState::new();
        presentation.playback.set(Playback {
            cursor: Cursor::Greeting(RosterSlot::new(3)),
            clock: Clock::Idle,
        });
        presentation.music_playing.set(true);
        presentation.music_muted.set(true);
        presentation.reset_for_session();
        assert_eq!(
            presentation.playback.get(),
            PresentationState::new().playback.get()
        );
        assert!(!presentation.music_playing.get());
        assert!(presentation.music_muted.get());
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
    use crate::ids::RosterSlot;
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
            current_ornament(false, Cursor::Greeting(RosterSlot::new(7)), &greetings),
            None
        );
        assert_eq!(
            current_ornament(true, Cursor::Greeting(RosterSlot::new(7)), &greetings),
            Some(RosterSlot::new(7))
        );
        assert_eq!(
            current_ornament(true, Cursor::Greeting(RosterSlot::new(8)), &greetings),
            Some(RosterSlot::new(8))
        );
        assert_eq!(current_ornament(true, Cursor::End, &greetings), None);
        assert_eq!(
            current_ornament(true, Cursor::Greeting(RosterSlot::new(9)), &greetings),
            None
        );
        assert_eq!(
            current_ornament(true, Cursor::Greeting(RosterSlot::new(7)), &[]),
            None
        );
    }

    #[test]
    fn missing_ornament_cursor_highlights_the_resolved_greeting() {
        let greetings = [greeting(8), greeting(11)];
        assert_eq!(
            current_ornament(true, Cursor::Greeting(RosterSlot::new(7)), &greetings),
            Some(RosterSlot::new(8))
        );
    }

    #[test]
    fn ornament_highlight_survives_insertions_before_current_greeting() {
        let mut greetings = vec![greeting(7), greeting(8)];
        let cursor = Cursor::Greeting(RosterSlot::new(8));

        greetings.insert(0, greeting(3));

        assert_eq!(
            current_ornament(true, cursor, &greetings),
            Some(RosterSlot::new(8))
        );
    }

    #[test]
    fn phase_operation_timeout_unlocks_and_stale_tickets_cannot_finish_new_work() {
        let admin = super::AdminState::new();
        let first = admin.begin_phase("campaign-1").unwrap();

        assert!(admin.phase_is_busy());
        assert!(admin.begin_phase("campaign-2").is_none());
        assert!(super::mark_phase_timed_out(
            &admin.phase_op,
            "campaign-1",
            &first
        ));
        assert!(!admin.phase_is_busy());

        let second = admin.begin_phase("campaign-1").unwrap();
        assert!(!super::mark_phase_timed_out(
            &admin.phase_op,
            "campaign-1",
            &first
        ));
        assert!(!admin.finish_phase("campaign-1", &first));
        assert!(admin.phase_is_current("campaign-1", &second));
        assert!(admin.finish_phase("campaign-1", &second));
        assert!(!admin.phase_is_busy());
    }

    #[test]
    fn session_reset_clears_submission_form_state() {
        let form = SubmissionState::new();
        let message = form.message.clone();
        form.message.set("draft".into());

        form.reset_for_session();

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

#[cfg(test)]
mod auth_reconcile_tests {
    use super::{AppState, Auth};

    #[test]
    fn each_auth_mutation_advances_the_active_reconciliation_revision() {
        let state = AppState::new();
        state.auth.set(Auth::Exchanging {
            ticket: std::rc::Rc::new(()),
            previous: None,
            reconcile: false,
            reconcile_revision: 0,
        });

        state.mark_auth_reconcile();
        assert!(matches!(
            state.auth.get_cloned(),
            Auth::Exchanging {
                reconcile: true,
                reconcile_revision: 1,
                ..
            }
        ));

        state.mark_auth_reconcile();
        assert!(matches!(
            state.auth.get_cloned(),
            Auth::Exchanging {
                reconcile: true,
                reconcile_revision: 2,
                ..
            }
        ));
    }
}

#[cfg(test)]
mod phase_tests {
    use super::{is_voting, CampaignPhase};

    #[test]
    fn only_a_loaded_voting_phase_is_voting() {
        assert!(is_voting(Some(CampaignPhase::Voting)));
        assert!(!is_voting(Some(CampaignPhase::Writing)));
        assert!(!is_voting(Some(CampaignPhase::Presentation)));
        assert!(!is_voting(None));
    }
}
