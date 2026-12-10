//! Загрузка данных с сервера и лайки.

use crate::api::admin::{self as admin_api, AdvanceError};
use crate::api::{get_json, post_json};
use crate::avatars::preload_avatar_images;
use crate::ids::GreetingSlot;
use crate::like::Pending;
use crate::models::{
    CampaignAdminItem, CampaignItemState, CampaignSummary, GreetingItemState, LikeResponse,
    Participant, ParticipantItemState, PhaseNotice, PhaseNoticeKind,
};
use crate::prelude::*;
use crate::state::{AppState, Remote, Session};
use crate::util::{report_for_session, set_note, within, REQUEST_TIMEOUT_MS};
use congratis_api_types::campaigns::{AdvanceCampaignPhaseResponse, CampaignPhase};
use congratis_api_types::greetings::{ActivityFeed, GreetingActivity, GreetingsResponse};
use gloo_timers::future::TimeoutFuture;
use std::collections::HashSet;
use std::rc::Rc;

const PHASE_REQUEST_TIMEOUT_MS: u32 = 20_000;

/// Runs the non-interruptible phase mutation. The view supplies only its result
/// presentation; timeout ownership and the post-mutation refresh live in data.
pub(crate) fn advance_campaign_phase(
    state: AppState,
    campaign: CampaignItemState,
    session: Rc<Session>,
    ticket: Rc<()>,
    expected: CampaignPhase,
    csrf: String,
    on_result: impl FnOnce(&AppState, &str, &Result<AdvanceCampaignPhaseResponse, AdvanceError>) -> bool
        + 'static,
) {
    let id = campaign.id.clone();

    // The timeout is cancellable and session-owned; the POST below is not.
    let timeout_auth = state.auth.clone();
    let timeout_operation = state.admin.phase_op.clone();
    let timeout_notice = campaign.phase_notice.clone();
    let timeout_session = session.clone();
    let timeout_ticket = ticket.clone();
    let timeout_id = id.clone();
    state.admin.phase_timeout_tasks.spawn(async move {
        TimeoutFuture::new(PHASE_REQUEST_TIMEOUT_MS).await;
        let session_is_current = timeout_auth
            .get_cloned()
            .session()
            .is_some_and(|current| Rc::ptr_eq(&current, &timeout_session));
        if session_is_current
            && crate::state::mark_phase_timed_out(&timeout_operation, &timeout_id, &timeout_ticket)
        {
            timeout_notice.set(Some(PhaseNotice {
                kind: PhaseNoticeKind::Error,
                text: "Сервер не отвечает. Обновите данные кампании и повторите попытку."
                    .to_owned(),
            }));
        }
    });

    state.app_tasks.clone().spawn(async move {
        let result = admin_api::advance_phase(&id, expected, &csrf).await;
        if let Err(AdvanceError::Other(error)) = &result {
            crate::util::end_session_for_request(&state, Some(&session), error);
        }

        // A server mutation may finish after logout. Its result may update neither
        // a different session nor a newer phase operation.
        if !state.holds_session(&session) {
            if state
                .current_session()
                .is_some_and(|current| Rc::ptr_eq(&current, &session))
            {
                state.admin.finish_phase(&id, &ticket);
            }
            return;
        }
        if !state.admin.phase_is_current(&id, &ticket) {
            return;
        }

        state.admin.cancel_phase_timeout();
        let refresh = on_result(&state, &id, &result);
        if refresh {
            let refresh_state = state.clone();
            let refresh_session = session.clone();
            let refresh_id = id.clone();
            let refresh_ticket = ticket.clone();
            refresh_state.session_tasks.clone().spawn(async move {
                load_campaigns(refresh_state.clone()).await;
                if !refresh_state.holds_session(&refresh_session)
                    || !refresh_state
                        .admin
                        .phase_is_current(&refresh_id, &refresh_ticket)
                {
                    return;
                }
                load_campaign_participants(refresh_state.clone(), &refresh_id).await;
                if refresh_state.holds_session(&refresh_session) {
                    refresh_state
                        .admin
                        .finish_phase(&refresh_id, &refresh_ticket);
                }
            });
        } else {
            state.admin.finish_phase(&id, &ticket);
        }
    });
}

/// Применяет подтверждённое сервером состояние лайка к реактивной строке.
fn apply_like(greeting: &GreetingItemState, response: &LikeResponse, was_liked: bool) {
    greeting.like_count.set(response.like_count);
    greeting.like_celebration.set(response.liked && !was_liked);
    greeting.liked_by_me.set(response.liked);
}

/// Переключает локальный лайк без побочных эффектов; используется для оптимистичного UI.
pub(crate) fn toggled(greeting: &Greeting) -> Greeting {
    let liked = !greeting.liked_by_me;
    let like_count = if liked {
        greeting.like_count.saturating_add(1)
    } else {
        greeting.like_count.saturating_sub(1)
    };
    Greeting {
        liked_by_me: liked,
        like_count,
        ..greeting.clone()
    }
}

/// Сохраняет только новые live-поздравления, появившиеся после начала запроса.
/// Старые элементы берутся исключительно из серверного снимка: удалённые на сервере
/// поздравления не должны воскресать из локального списка.
pub(crate) fn merge_greetings(
    fetched: Vec<Greeting>,
    initial: &[Greeting],
    live: Vec<Greeting>,
) -> Vec<Greeting> {
    let initial_ids = initial
        .iter()
        .map(|greeting| greeting.id.as_str())
        .collect::<HashSet<_>>();
    let fetched_numbers = fetched
        .iter()
        .map(|greeting| greeting.ornament_number)
        .collect::<HashSet<_>>();

    let mut merged = fetched;
    merged.extend(live.into_iter().filter(|greeting| {
        !initial_ids.contains(greeting.id.as_str())
            && !fetched_numbers.contains(&greeting.ornament_number)
    }));
    merged.sort_by_key(|greeting| greeting.ornament_number);
    merged
}

/// Не переносит live-элементы между разными фазами: номера шаров в Voting
/// синтетические, а в Presentation соответствуют настоящим участникам.
fn merge_phase_greetings(
    fetched: Vec<Greeting>,
    initial: &[Greeting],
    live: Vec<Greeting>,
    same_phase: bool,
) -> Vec<Greeting> {
    if same_phase {
        merge_greetings(fetched, initial, live)
    } else {
        fetched
    }
}

/// Фазы монотонны: поздно завершившийся запрос предыдущей фазы не должен
/// перезаписывать более новый projection.
fn should_apply_phase_response(
    incoming: congratis_api_types::campaigns::CampaignPhase,
    current: Option<congratis_api_types::campaigns::CampaignPhase>,
) -> bool {
    match current {
        None => true,
        Some(current) => incoming >= current,
    }
}

/// Приводит `MutableVec` к серверному снимку, сохраняя `Mutable`-поля существующих строк.
///
/// Строки сопоставляются по ключу (`same`): найденная строка перемещается на нужное место
/// и обновляется на месте (`update`), новая вставляется (`create`), лишние в хвосте
/// удаляются. Коллекция эмитит только diff'ы insert/move/remove, поэтому DOM-поддеревья
/// строк, фокус и скролл переживают обновление. Живые поля (online, filling)
/// сохраняются тем, что `update` их просто не трогает.
pub(crate) fn sync_keyed<T, I>(
    current: &mut futures_signals::signal_vec::MutableVecLockMut<'_, T>,
    incoming: &[I],
    same: impl Fn(&T, &I) -> bool,
    update: impl Fn(&T, &I),
    create: impl Fn(&I) -> T,
) where
    T: Clone,
{
    for (target_index, item) in incoming.iter().enumerate() {
        if let Some(existing_index) =
            (target_index..current.len()).find(|&index| same(&current[index], item))
        {
            if existing_index != target_index {
                current.move_from_to(existing_index, target_index);
            }
            update(&current[target_index], item);
        } else {
            current.insert_cloned(target_index, create(item));
        }
    }
    while current.len() > incoming.len() {
        current.pop();
    }
}

/// Runs the non-idempotent like mutation only while the authoritative projection is Voting.
pub(crate) fn spawn_toggle_like(state: &AppState, slot: GreetingSlot) {
    let task_state = state.clone();
    state.app_tasks.clone().spawn(async move {
        toggle_greeting_like(task_state, slot).await;
    });
}

pub(crate) async fn toggle_greeting_like(state: AppState, slot: GreetingSlot) {
    // The phase gate is deliberately the first operation: no request or pending state
    // can be created by a stale control after Voting has ended.
    if !crate::like::is_voting(
        state
            .greetings_projection
            .get_cloned()
            .map(|projection| projection.phase()),
    ) {
        return;
    }
    let Some(session) = state.authenticated_session() else {
        return;
    };
    let row = state
        .greetings
        .lock_ref()
        .iter()
        .find(|greeting| greeting.slot() == slot)
        .cloned();
    let Some(row) = row else {
        return;
    };
    // Собственное поздравление лайкать нельзя, даже если контрол как-то оказался доступен.
    let phase = state
        .greetings_projection
        .get_cloned()
        .map(|projection| projection.phase());
    if !crate::like::can_toggle_like(phase, row.is_mine.get()) {
        return;
    }
    let previous = row.to_api();

    // A row-local signal drives its own glow; the keyed set prevents duplicate POSTs.
    let Some(pending) =
        Pending::acquire(state.pending_likes.clone(), slot, row.like_pending.clone())
    else {
        return;
    };

    let csrf = state.csrf();
    let optimistic = toggled(&previous);
    row.like_count.set(optimistic.like_count);
    row.liked_by_me.set(optimistic.liked_by_me);

    let result = within(
        REQUEST_TIMEOUT_MS,
        post_json::<LikeResponse>(
            &format!("/api/greetings/{}/like", previous.id),
            &serde_json::json!({}),
            Some(&csrf),
        ),
    )
    .await;

    // The POST may complete after logout or a session exchange. Its server effect
    // remains, but only its originating authenticated session may update this UI.
    if !state.holds_session(&session) {
        if state
            .current_session()
            .is_some_and(|current| Rc::ptr_eq(&current, &session))
        {
            row.like_count.set(previous.like_count);
            row.liked_by_me.set(previous.liked_by_me);
        }
        return;
    }

    match result {
        Ok(response) => {
            apply_like(&row, &response, previous.liked_by_me);
        }
        Err(error) => {
            // Roll back the optimistic projection first. A network/timeout/5xx error
            // is ambiguous, so the subsequent authoritative read decides whether
            // the server actually committed the like.
            row.like_count.set(previous.like_count);
            row.liked_by_me.set(previous.liked_by_me);
            let ambiguous = error.is_ambiguous();
            drop(pending);
            if ambiguous && state.holds_session(&session) {
                load_greetings(state.clone()).await;
            }
            if error.ends_session() {
                crate::util::end_session_for_request(&state, Some(&session), &error);
            } else {
                set_note(&state, format!("Не удалось сохранить лайк: {error}"));
            }
        }
    }
}

pub(crate) async fn refresh_leaderboard(state: AppState) {
    let request_session = state.current_session();
    let result = get_json::<Vec<crate::models::LeaderboardEntry>>("/api/leaderboard").await;
    if let Some(entries) = report_for_session(
        &state,
        request_session.as_ref(),
        "Не удалось обновить рейтинг",
        result,
    ) {
        state.leaderboard.set(entries);
    }
}

/// Объединяет снимок сервера с уже известными событиями: снимок мог устареть относительно SSE.
/// Порядок — от новых к старым.
fn merge_activity(
    previous: &[GreetingActivity],
    snapshot: Vec<GreetingActivity>,
) -> Vec<GreetingActivity> {
    let mut items = snapshot;
    for item in previous {
        if !items
            .iter()
            .any(|current| current.participant_number == item.participant_number)
        {
            items.push(item.clone());
        }
    }
    items.sort_by_key(|item| std::cmp::Reverse(item.submitted_at));
    items
}

/// Приводит ленту к `items` по ключу `participant_number`: карточки существующих участников
/// не пересоздаются, а изменившаяся запись заменяется ровно в своей позиции.
fn apply_activity(vec: &MutableVec<GreetingActivity>, items: &[GreetingActivity]) {
    let mut current = vec.lock_mut();
    sync_keyed(
        &mut current,
        items,
        |row, item| row.participant_number == item.participant_number,
        |_, _| {},
        |item| item.clone(),
    );
    for (index, item) in items.iter().enumerate() {
        if current[index] != *item {
            current.set_cloned(index, item.clone());
        }
    }
}

/// Loads the text-free activity snapshot on entry and after SSE reconnects.
pub(crate) async fn load_activity(state: AppState) {
    let request_session = state.current_session();
    let result = get_json::<ActivityFeed>("/api/activity").await;
    if let Some(snapshot) = report_for_session(
        &state,
        request_session.as_ref(),
        "Не удалось обновить ленту событий",
        result,
    ) {
        let merged = merge_activity(&state.activity.lock_ref(), snapshot.items);
        apply_activity(&state.activity, &merged);
        state
            .submitted_count
            .set_neq(snapshot.submitted_count.max(state.submitted_count.get()));
    }
}

pub(crate) async fn load_greetings(state: AppState) {
    let request_session = state.current_session();
    // Capture the collection before awaiting the request. Only additions made after
    // this point may be retained alongside the authoritative server snapshot.
    let initial_live = state
        .greetings
        .lock_ref()
        .iter()
        .map(GreetingItemState::to_api)
        .collect::<Vec<_>>();
    let first_load = state.greetings_status.lock_ref().data().is_none();
    if first_load {
        state.greetings_status.set(Remote::Loading);
    }
    let result = get_json::<GreetingsResponse>("/api/greetings").await;
    if let Some(response) = report_for_session(
        &state,
        request_session.as_ref(),
        "Не удалось загрузить поздравления",
        result,
    ) {
        let previous_phase = state
            .greetings_projection
            .get_cloned()
            .map(|previous| previous.phase());
        if !should_apply_phase_response(response.phase(), previous_phase) {
            return;
        }
        let same_phase = previous_phase == Some(response.phase());
        let response_phase = response.phase();
        state.greetings_projection.set_neq(Some(response.clone()));
        let is_presentation = matches!(&response, GreetingsResponse::Presentation { .. });
        let items: Vec<Greeting> = match response {
            GreetingsResponse::Writing { items } => items
                .into_iter()
                .map(|item| Greeting {
                    id: item.id,
                    ornament_number: item.ornament_number,
                    display_name: item.author.display_name,
                    surname: item.author.surname,
                    first_name: item.author.first_name,
                    avatar_url: item.author.avatar_url,
                    message: item.message,
                    like_count: 0,
                    liked_by_me: false,
                    is_mine: item.is_mine,
                    can_like: false,
                })
                .collect(),
            GreetingsResponse::Voting { items } => items
                .into_iter()
                .map(|item| Greeting {
                    id: item.id,
                    ornament_number: item.ornament_number,
                    display_name: String::new(),
                    surname: String::new(),
                    first_name: String::new(),
                    avatar_url: None,
                    message: item.message,
                    like_count: 0,
                    liked_by_me: item.liked_by_me,
                    is_mine: item.is_mine,
                    can_like: item.can_like,
                })
                .collect(),
            GreetingsResponse::Presentation { items } => items
                .into_iter()
                .map(|item| Greeting {
                    id: item.id,
                    ornament_number: item.ornament_number,
                    display_name: item.author.display_name,
                    surname: item.author.surname,
                    first_name: item.author.first_name,
                    avatar_url: item.author.avatar_url,
                    message: item.message,
                    like_count: item.like_count,
                    liked_by_me: false,
                    is_mine: false,
                    can_like: false,
                })
                .collect(),
        };
        // Preserve only new live entries added after this request began. The fetched
        // snapshot remains authoritative for entries that already existed.
        let live = state
            .greetings
            .lock_ref()
            .iter()
            .map(GreetingItemState::to_api)
            .collect();
        let items = merge_phase_greetings(items, &initial_live, live, same_phase);
        // Campaign summary is authoritative for the total. In writing, the greeting
        // projection intentionally contains only this participant's own greeting.
        // Start image requests before the participant opens a filled ornament.
        preload_avatar_images(&items);

        // Reconcile by immutable greeting id: retain each item's Mutable handles and
        // emit only insert/move/remove diffs for the collection itself.
        let phase = response_phase;
        sync_keyed(
            &mut state.greetings.lock_mut(),
            &items,
            |row, item| row.id == item.id,
            |row, item| row.update_from(item, phase),
            |item| GreetingItemState::new(item, phase),
        );
        state.greetings_status.set(Remote::Ready {
            data: (),
            stale_error: None,
        });
        if is_presentation {
            refresh_leaderboard(state.clone()).await;
        }
    } else if first_load {
        state.greetings_status.set(Remote::Failed(
            "Не удалось загрузить поздравления".to_owned(),
        ));
    }
}

/// Общая часть уведомления о показе локального снимка после ошибки обновления.
pub(crate) const STALE_DATA_NOTE: &str =
    "Показаны последние загруженные данные; они могут быть устаревшими";

pub(crate) async fn load_campaigns(state: AppState) {
    let request_session = state.current_session();
    let first_load = state.admin.campaigns_status.lock_ref().data().is_none();
    if first_load {
        state.admin.campaigns_status.set(Remote::Loading);
    }
    let fetched = match get_json::<Vec<CampaignAdminItem>>("/api/admin/campaigns").await {
        Ok(items) => items,
        Err(error) => {
            crate::util::end_session_for_request(&state, request_session.as_ref(), &error);
            let previous = std::mem::take(&mut *state.admin.campaigns_status.lock_mut());
            state
                .admin
                .campaigns_status
                .set(previous.with_error(error.to_string()));
            if !matches!(
                &error,
                crate::api::ApiError::Unauthorized
                    | crate::api::ApiError::UnauthorizedMessage(_)
                    | crate::api::ApiError::SessionReplaced
            ) {
                set_note(
                    &state,
                    format!("Не удалось обновить кампании: {error}. {STALE_DATA_NOTE}."),
                );
            }
            return;
        }
    };
    let missing_presence = {
        let presence = state.admin.presence.campaign_online.lock_ref();
        fetched
            .iter()
            .filter(|item| !presence.contains_key(&item.id))
            .map(|item| (item.id.clone(), item.online_count))
            .collect::<Vec<_>>()
    };
    if !missing_presence.is_empty() {
        let mut presence = state.admin.presence.campaign_online.lock_mut();
        for (id, count) in missing_presence {
            presence.insert_cloned(id, count);
        }
    }
    sync_keyed(
        &mut state.admin.campaigns.lock_mut(),
        &fetched,
        |row, item| row.id == item.id,
        CampaignItemState::update_from,
        CampaignItemState::new,
    );
    state.admin.campaigns_status.set(Remote::Ready {
        data: (),
        stale_error: None,
    });

    let selected_id = state.admin.selected_id.get_cloned();
    let selected_exists = selected_id
        .as_deref()
        .is_some_and(|id| state.admin.campaign_by_id(id).is_some());
    if selected_id.is_some() && !selected_exists {
        state.admin.select(None);
    }
    if first_load && state.admin.selected_id.get_cloned().is_none() {
        let first_id = state
            .admin
            .campaigns
            .lock_ref()
            .first()
            .map(|row| row.id.clone());
        if let Some(id) = first_id {
            state.admin.select(Some(id));
        }
    }
}

/// Request a fresh selection-scoped participant snapshot through the shared signal.
pub(crate) async fn load_campaign_participants(state: AppState, campaign_id: &str) {
    if state.admin.selected_id.get_cloned().as_deref() == Some(campaign_id) {
        state.admin.refresh_selection();
    }
}

/// The screen's selection future owns this request. Changing the selected ID or refresh input
/// drops the previous future, while the ID check protects against late completion.
pub(crate) async fn fetch_campaign_participants(state: AppState, campaign_id: &str) {
    let request_session = state.current_session();
    if state.admin.selected_id.get_cloned().as_deref() != Some(campaign_id) {
        return;
    }
    let selected_phase = state
        .admin
        .campaign_by_id(campaign_id)
        .map(|row| row.phase.get());
    if selected_phase == Some(CampaignPhase::Voting) {
        state.admin.campaign_participants.lock_mut().clear();
        state.admin.campaign_participants_status.set(Remote::Ready {
            data: (),
            stale_error: None,
        });
        return;
    }
    if state
        .admin
        .campaign_participants_status
        .lock_ref()
        .data()
        .is_none()
    {
        state
            .admin
            .campaign_participants_status
            .set(Remote::Loading);
    }
    let path = format!("/api/admin/campaigns/{campaign_id}/participants");
    let fetched = get_json::<Vec<Participant>>(&path).await;
    if state.admin.selected_id.get_cloned().as_deref() != Some(campaign_id) {
        return;
    }
    let fetched = match fetched {
        Ok(items) => items,
        Err(error) => {
            crate::util::end_session_for_request(&state, request_session.as_ref(), &error);
            let previous =
                std::mem::take(&mut *state.admin.campaign_participants_status.lock_mut());
            state
                .admin
                .campaign_participants_status
                .set(previous.with_error(error.to_string()));
            if !matches!(
                &error,
                crate::api::ApiError::Unauthorized
                    | crate::api::ApiError::UnauthorizedMessage(_)
                    | crate::api::ApiError::SessionReplaced
            ) {
                set_note(
                    &state,
                    format!("Не удалось обновить участников кампании: {error}. {STALE_DATA_NOTE}."),
                );
            }
            return;
        }
    };
    sync_keyed(
        &mut state.admin.campaign_participants.lock_mut(),
        &fetched,
        |row, item| row.ornament_number == item.ornament_number,
        |row, item| {
            let (online, filling) = (row.online.get(), row.filling.get());
            row.update_from(item);
            row.online.set_neq(online);
            row.filling.set_neq(filling);
        },
        ParticipantItemState::new,
    );
    state.admin.campaign_participants_status.set(Remote::Ready {
        data: (),
        stale_error: None,
    });
}

pub(crate) async fn refresh_selected(state: AppState) {
    load_campaigns(state.clone()).await;
    state.admin.refresh_selection();
}

/// Загружает страницу «Ссылки». `notify = false` для фонового обновления: ошибка
/// сохраняет прежний снимок и не засоряет уведомления.
pub(crate) async fn load_campaign_links(state: AppState, campaign_id: &str, notify: bool) {
    let request_session = state.current_session();
    if state.admin.selected_id.get_cloned().as_deref() != Some(campaign_id) {
        return;
    }
    if state.admin.campaign_links.lock_ref().data().is_none() {
        state.admin.campaign_links.set(Remote::Loading);
    }
    let result = crate::api::admin::campaign_links(campaign_id).await;
    if state.admin.selected_id.get_cloned().as_deref() != Some(campaign_id) {
        return;
    }
    match result {
        Ok(links) => state.admin.campaign_links.set(Remote::Ready {
            data: links,
            stale_error: None,
        }),
        Err(error) => {
            crate::util::end_session_for_request(&state, request_session.as_ref(), &error);
            let message = error.to_string();
            let previous = std::mem::take(&mut *state.admin.campaign_links.lock_mut());
            state
                .admin
                .campaign_links
                .set(previous.with_error(message.clone()));
            if notify
                && !matches!(
                    &error,
                    crate::api::ApiError::Unauthorized
                        | crate::api::ApiError::UnauthorizedMessage(_)
                        | crate::api::ApiError::SessionReplaced
                )
            {
                set_note(
                    &state,
                    format!("Не удалось обновить ссылки кампании: {message}. {STALE_DATA_NOTE}."),
                );
            }
        }
    }
}

/// Campaign summaries are scoped to participant sessions; admin sessions have no campaign.
pub(crate) const fn should_load_campaign_summary(is_admin: bool) -> bool {
    !is_admin
}

pub(crate) async fn load_campaign(state: AppState) {
    let request_session = state.current_session();
    let result = get_json::<CampaignSummary>("/api/campaign").await;
    if let Some(summary) = report_for_session(
        &state,
        request_session.as_ref(),
        "Не удалось загрузить параметры кампании",
        result,
    ) {
        state.campaign_count.set_neq(summary.participant_count);
        state
            .submitted_count
            .set_neq(summary.submitted_count.max(state.submitted_count.get()));
        state.campaign_title.set_neq(summary.campaign_name);
    }
}

#[cfg(test)]
mod reducer_tests {
    use super::{
        apply_activity, apply_like, merge_activity, merge_greetings, merge_phase_greetings,
        should_apply_phase_response, sync_keyed, toggled,
    };
    use crate::models::{GreetingItemState, LikeResponse};
    use congratis_api_types::greetings::{Greeting, GreetingActivity};

    fn greeting(number: i16, message: &str) -> Greeting {
        Greeting {
            id: format!("test-greeting-{number}"),
            ornament_number: number,
            display_name: format!("Participant {number}"),
            surname: String::new(),
            first_name: String::new(),
            avatar_url: None,
            message: message.to_owned(),
            like_count: 0,
            liked_by_me: false,
            is_mine: false,
            can_like: false,
        }
    }

    #[test]
    fn campaign_summary_is_loaded_only_for_participant_sessions() {
        assert!(super::should_load_campaign_summary(false));
        assert!(!super::should_load_campaign_summary(true));
    }

    #[test]
    fn merge_greetings_drops_stale_items_and_keeps_only_new_live_additions() {
        let initial = vec![greeting(1, "removed"), greeting(2, "old")];
        let fetched = vec![greeting(2, "snapshot"), greeting(3, "new")];
        let live = vec![
            greeting(1, "stale removed"),
            greeting(2, "stale duplicate"),
            greeting(3, "live duplicate"),
            greeting(4, "arrived during request"),
        ];

        let merged = merge_greetings(fetched, &initial, live);

        assert_eq!(
            merged
                .iter()
                .map(|item| item.ornament_number)
                .collect::<Vec<_>>(),
            vec![2, 3, 4]
        );
        assert_eq!(merged[0].message, "snapshot");
        assert_eq!(merged[1].message, "new");
        assert_eq!(merged[2].message, "arrived during request");
    }

    #[test]
    fn phase_transition_discards_live_items_from_the_previous_projection() {
        let initial = vec![greeting(1, "old")];
        let fetched = vec![greeting(1, "presentation")];
        let live = vec![greeting(1, "live old"), greeting(2, "new old phase")];

        let merged = merge_phase_greetings(fetched.clone(), &initial, live.clone(), false);
        assert_eq!(merged, fetched);

        let same_phase =
            merge_phase_greetings(vec![greeting(1, "presentation")], &initial, live, true);
        assert_eq!(
            same_phase
                .iter()
                .map(|item| item.ornament_number)
                .collect::<Vec<_>>(),
            vec![1, 2]
        );
        assert_eq!(same_phase[0].message, "presentation");
    }

    #[test]
    fn late_response_from_an_earlier_phase_is_ignored() {
        use congratis_api_types::campaigns::CampaignPhase::{Presentation, Voting, Writing};

        assert!(should_apply_phase_response(Writing, None));
        assert!(should_apply_phase_response(Voting, Some(Writing)));
        assert!(should_apply_phase_response(Presentation, Some(Voting)));
        assert!(should_apply_phase_response(
            Presentation,
            Some(Presentation)
        ));
        assert!(!should_apply_phase_response(Voting, Some(Presentation)));
        assert!(!should_apply_phase_response(Writing, Some(Voting)));
    }

    #[test]
    fn apply_like_updates_the_reactive_greeting_from_server_response() {
        let row = GreetingItemState::new(
            &greeting(2, "two"),
            congratis_api_types::campaigns::CampaignPhase::Voting,
        );
        let response = LikeResponse {
            liked: true,
            like_count: 4,
        };

        apply_like(&row, &response, false);

        assert_eq!(row.like_count.get(), 4);
        assert!(row.liked_by_me.get());
        assert!(row.like_celebration.get());
    }

    #[test]
    fn toggled_changes_like_state_and_count_reversibly() {
        let original = greeting(1, "one");
        let liked = toggled(&original);
        assert_eq!(liked.like_count, 1);
        assert!(liked.liked_by_me);
        assert_eq!(toggled(&liked), original);
    }

    #[test]
    fn toggled_handles_inconsistent_liked_zero_count_without_underflow() {
        let mut inconsistent = greeting(1, "one");
        inconsistent.liked_by_me = true;
        inconsistent.like_count = 0;

        let unliked = toggled(&inconsistent);
        assert!(!unliked.liked_by_me);
        assert_eq!(unliked.like_count, 0);

        // Saturating arithmetic intentionally does not promise involution for
        // inconsistent server snapshots (liked=true with count=0).
        let liked_again = toggled(&unliked);
        assert!(liked_again.liked_by_me);
        assert_eq!(liked_again.like_count, 1);
    }

    #[derive(Clone)]
    struct Row {
        id: u8,
        label: futures_signals::signal::Mutable<String>,
        online: futures_signals::signal::Mutable<bool>,
    }

    impl Row {
        fn new(id: u8, label: &str) -> Self {
            Self {
                id,
                label: futures_signals::signal::Mutable::new(label.to_owned()),
                online: futures_signals::signal::Mutable::new(false),
            }
        }
    }

    fn sync(vec: &futures_signals::signal_vec::MutableVec<Row>, incoming: &[(u8, &str)]) {
        sync_keyed(
            &mut vec.lock_mut(),
            incoming,
            |row, (id, _)| row.id == *id,
            |row, (_, label)| row.label.set_neq((*label).to_owned()),
            |(id, label)| Row::new(*id, label),
        );
    }

    fn ids(vec: &futures_signals::signal_vec::MutableVec<Row>) -> Vec<u8> {
        vec.lock_ref().iter().map(|row| row.id).collect()
    }

    #[test]
    fn sync_keyed_inserts_reorders_and_removes_to_match_the_snapshot() {
        let vec = futures_signals::signal_vec::MutableVec::new();
        sync(&vec, &[(1, "a"), (2, "b"), (3, "c")]);
        assert_eq!(ids(&vec), vec![1, 2, 3]);

        sync(&vec, &[(3, "c"), (1, "a"), (4, "d")]);
        assert_eq!(ids(&vec), vec![3, 1, 4]);

        sync(&vec, &[]);
        assert!(ids(&vec).is_empty());
    }

    #[test]
    fn sync_keyed_updates_existing_rows_in_place_keeping_their_handles() {
        let vec = futures_signals::signal_vec::MutableVec::new();
        sync(&vec, &[(1, "old"), (2, "other")]);
        let handle = vec.lock_ref()[0].label.clone();

        // Строка 1 переезжает и обновляется: тот же `Mutable`, а не пересоздание.
        sync(&vec, &[(2, "other"), (1, "new")]);

        assert_eq!(handle.get_cloned(), "new");
        assert_eq!(vec.lock_ref()[1].label.get_cloned(), "new");
    }

    #[test]
    fn sync_keyed_keeps_live_fields_that_update_does_not_touch() {
        let vec = futures_signals::signal_vec::MutableVec::new();
        sync(&vec, &[(1, "a"), (2, "b")]);
        vec.lock_ref()[1].online.set(true);

        sync(&vec, &[(2, "b2"), (3, "c")]);

        let rows = vec.lock_ref();
        assert!(
            rows[0].online.get(),
            "online сохраняется у совпавшей строки"
        );
        assert!(
            !rows[1].online.get(),
            "новая строка начинает с чистыми live-полями"
        );
    }

    fn activity(number: i16, name: &str, submitted_at: i64) -> GreetingActivity {
        GreetingActivity {
            participant_number: number,
            author: congratis_api_types::greetings::GreetingAuthor {
                display_name: name.to_owned(),
                surname: String::new(),
                first_name: name.to_owned(),
                avatar_url: None,
            },
            submitted_at,
        }
    }

    fn numbers(vec: &futures_signals::signal_vec::MutableVec<GreetingActivity>) -> Vec<i16> {
        vec.lock_ref()
            .iter()
            .map(|item| item.participant_number)
            .collect()
    }

    #[test]
    fn merge_activity_keeps_events_the_snapshot_has_not_seen_newest_first() {
        let previous = [activity(7, "sse", 30), activity(1, "old", 10)];
        let snapshot = vec![activity(1, "fresh", 10), activity(2, "b", 20)];

        let merged = merge_activity(&previous, snapshot);

        assert_eq!(
            merged
                .iter()
                .map(|i| i.participant_number)
                .collect::<Vec<_>>(),
            vec![7, 2, 1]
        );
        // Для общего ключа побеждает снимок сервера.
        assert_eq!(merged[2].author.display_name, "fresh");
    }

    #[test]
    fn apply_activity_replaces_only_changed_rows_in_place() {
        let vec = futures_signals::signal_vec::MutableVec::new();
        apply_activity(&vec, &[activity(2, "b", 20), activity(1, "a", 10)]);
        assert_eq!(numbers(&vec), vec![2, 1]);

        apply_activity(
            &vec,
            &[
                activity(3, "c", 30),
                activity(2, "b2", 20),
                activity(1, "a", 10),
            ],
        );

        assert_eq!(numbers(&vec), vec![3, 2, 1]);
        assert_eq!(vec.lock_ref()[1].author.display_name, "b2");

        apply_activity(&vec, &[]);
        assert!(numbers(&vec).is_empty());
    }
}
