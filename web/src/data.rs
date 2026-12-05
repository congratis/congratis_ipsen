//! Загрузка данных с сервера и лайки.

use crate::api::{get_json, post_json};
use crate::avatars::preload_avatar_images;
use crate::models::{
    CampaignAdminItem, CampaignItemState, CampaignSummary, GreetingItemState, LikeResponse,
    Participant, ParticipantItemState,
};
use crate::prelude::*;
use crate::state::{AppState, Remote};
use crate::util::{report, set_note};
use congratis_api_types::campaigns::CampaignPhase;
use congratis_api_types::greetings::{ActivityFeed, GreetingsResponse};
#[cfg(test)]
use std::collections::HashMap;
use std::collections::HashSet;

/// Обновляет лайк в локальном списке по ответу API.
#[cfg(test)]
pub(crate) fn apply_like(list: &mut [Greeting], number: i16, response: &LikeResponse) {
    if let Some(greeting) = list
        .iter_mut()
        .find(|greeting| greeting.ornament_number == number)
    {
        greeting.like_count = response.like_count;
        greeting.liked_by_me = response.liked;
    }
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

/// Тестовый helper: вставляет поздравление или обновляет существующее, сохраняя лайки.
#[cfg(test)]
pub(crate) fn upsert(list: &mut Vec<Greeting>, new: Greeting) {
    match list.binary_search_by_key(&new.ornament_number, |greeting| greeting.ornament_number) {
        Ok(index) => {
            let (like_count, liked_by_me) = (list[index].like_count, list[index].liked_by_me);
            list[index] = Greeting {
                like_count,
                liked_by_me,
                ..new
            };
        }
        Err(index) => list.insert(index, new),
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

/// Переносит выбранные realtime-поля со старого снимка на соответствующие свежие записи.
#[cfg(test)]
pub(crate) fn carry_over<T, K>(
    fresh: Vec<T>,
    old: &[T],
    key: impl Fn(&T) -> K,
    copy: impl Fn(&mut T, &T),
) -> Vec<T>
where
    K: Eq + std::hash::Hash,
{
    let old_by_key: HashMap<K, &T> = old.iter().map(|item| (key(item), item)).collect();
    fresh
        .into_iter()
        .map(|mut item| {
            if let Some(previous) = old_by_key.get(&key(&item)).copied() {
                copy(&mut item, previous);
            }
            item
        })
        .collect()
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

fn update_greeting(state: &AppState, number: i16, update: impl FnOnce(&GreetingItemState)) {
    if let Some(greeting) = state
        .greetings
        .lock_ref()
        .iter()
        .find(|greeting| greeting.ornament_number == number)
    {
        update(greeting);
    }
}

pub(crate) async fn toggle_greeting_like(state: AppState, ornament_number: i16) {
    let previous = state
        .greetings
        .lock_ref()
        .iter()
        .find(|greeting| greeting.ornament_number == ornament_number)
        .map(GreetingItemState::to_api);
    let Some(previous) = previous else {
        return;
    };

    // Only one request per greeting may be in flight; this keeps rollback deterministic.
    if !state.pending_likes.lock_mut().insert(ornament_number) {
        return;
    }

    let csrf = state.csrf();
    let optimistic = toggled(&previous);
    update_greeting(&state, ornament_number, |greeting| {
        greeting.like_count.set(optimistic.like_count);
        greeting.liked_by_me.set(optimistic.liked_by_me);
    });

    let result = post_json::<LikeResponse>(
        &format!("/api/greetings/{}/like", previous.id),
        &serde_json::json!({}),
        Some(&csrf),
    )
    .await;
    match report(&state, "Не удалось сохранить лайк", result) {
        Some(response) => {
            state.pending_likes.lock_mut().remove(&ornament_number);
            update_greeting(&state, ornament_number, |greeting| {
                greeting.like_count.set(response.like_count);
                greeting.liked_by_me.set(response.liked);
            });
        }
        None => {
            state.pending_likes.lock_mut().remove(&ornament_number);
            // Restore the exact pre-request snapshot, not an inversion of current state.
            update_greeting(&state, ornament_number, |greeting| {
                greeting.like_count.set(previous.like_count);
                greeting.liked_by_me.set(previous.liked_by_me);
            });
        }
    }
}

pub(crate) async fn refresh_leaderboard(state: AppState) {
    let result = get_json::<Vec<crate::models::LeaderboardEntry>>("/api/leaderboard").await;
    if let Some(entries) = report(&state, "Не удалось обновить рейтинг", result)
    {
        state.leaderboard.set(entries);
    }
}

/// Loads the text-free activity snapshot on entry and after SSE reconnects.
pub(crate) async fn load_activity(state: AppState) {
    let result = get_json::<ActivityFeed>("/api/activity").await;
    if let Some(snapshot) = report(&state, "Не удалось обновить ленту событий", result)
    {
        let previous = state.activity.get_cloned();
        let mut items = snapshot.items;
        for item in previous {
            if !items
                .iter()
                .any(|current| current.participant_number == item.participant_number)
            {
                items.push(item);
            }
        }
        items.sort_by_key(|item| std::cmp::Reverse(item.submitted_at));
        state.activity.set(items);
        state
            .submitted_count
            .set_neq(snapshot.submitted_count.max(state.submitted_count.get()));
    }
}

pub(crate) async fn load_greetings(state: AppState) {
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
    if let Some(response) = report(&state, "Не удалось загрузить поздравления", result)
    {
        let previous_phase = state
            .greetings_projection
            .get_cloned()
            .map(|previous| previous.phase());
        if !should_apply_phase_response(response.phase(), previous_phase) {
            return;
        }
        let same_phase = previous_phase == Some(response.phase());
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
        sync_keyed(
            &mut state.greetings.lock_mut(),
            &items,
            |row, item| row.id == item.id,
            GreetingItemState::update_from,
            GreetingItemState::new,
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

/// Результат сверки свежего списка кампаний с локальным снимком.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Reconciled {
    pub(crate) items: Vec<CampaignAdminItem>,
    pub(crate) selected: Option<CampaignAdminItem>,
    pub(crate) changed: bool,
}

/// Сверяет серверный снимок с локальным состоянием без обращения к браузеру.
pub(crate) fn reconcile_campaigns(
    previous: &[CampaignAdminItem],
    fetched: Vec<CampaignAdminItem>,
    selected: Option<&CampaignAdminItem>,
) -> Reconciled {
    // Realtime online counts live in AdminPresence, not in this server snapshot.
    let items = fetched;
    let selected = selected.map(|current| {
        items
            .iter()
            .find(|item| item.id == current.id)
            .cloned()
            .map(|item| CampaignAdminItem {
                // The selected campaign is a server snapshot too; its live counter
                // is rendered from AdminPresence and must not trigger a selection update.
                online_count: current.online_count,
                ..item
            })
            .unwrap_or_else(|| current.clone())
    });
    let changed = previous.len() != items.len()
        || previous.iter().zip(&items).any(|(old, new)| {
            old.id != new.id
                || old.phase != new.phase
                || old.name != new.name
                || old.created_at != new.created_at
                || old.participant_count != new.participant_count
                || old.submitted_count != new.submitted_count
        });
    Reconciled {
        items,
        selected,
        changed,
    }
}

pub(crate) async fn load_campaigns(state: AppState) {
    let first_load = state.admin.campaigns_status.lock_ref().data().is_none();
    if first_load {
        state.admin.campaigns_status.set(Remote::Loading);
    }
    let fetched = match get_json::<Vec<CampaignAdminItem>>("/api/admin/campaigns").await {
        Ok(items) => items,
        Err(error) => {
            let previous = std::mem::take(&mut *state.admin.campaigns_status.lock_mut());
            state
                .admin
                .campaigns_status
                .set(previous.with_error(error.to_string()));
            set_note(
                &state,
                format!("Не удалось обновить кампании: {error}. {STALE_DATA_NOTE}."),
            );
            return;
        }
    };

    // Seed each campaign's keyed counter only once. Realtime owns subsequent updates.
    let missing_presence = {
        let presence = state.admin.presence.campaign_online.lock_ref();
        fetched
            .iter()
            .filter(|campaign| !presence.contains_key(&campaign.id))
            .map(|campaign| (campaign.id.clone(), campaign.online_count))
            .collect::<Vec<_>>()
    };
    if !missing_presence.is_empty() {
        let mut presence = state.admin.presence.campaign_online.lock_mut();
        for (campaign_id, online_count) in missing_presence {
            presence.insert_cloned(campaign_id, online_count);
        }
    }

    let previous = state
        .admin
        .campaigns
        .lock_ref()
        .iter()
        .map(CampaignItemState::to_api)
        .collect::<Vec<_>>();
    let selected = state.admin.selected_campaign.lock_ref().clone();
    let reconciled = reconcile_campaigns(&previous, fetched, selected.as_ref());

    state
        .admin
        .selected_campaign
        .set_neq(reconciled.selected.clone());

    // Keyed reconciliation emits insert/move/remove diffs and updates stable row models
    // in place, preserving each row's Mutable handles and its DOM subtree.
    sync_keyed(
        &mut state.admin.campaigns.lock_mut(),
        &reconciled.items,
        |row, item| row.id == item.id,
        CampaignItemState::update_from,
        CampaignItemState::new,
    );
    state.admin.campaigns_status.set(Remote::Ready {
        data: (),
        stale_error: None,
    });

    // Автовыбор первой кампании выполняется только при самой первой загрузке.
    if first_load && selected.is_none() {
        if let Some(first) = reconciled.items.first() {
            state.admin.selected_campaign.set_neq(Some(first.clone()));
            load_campaign_participants(state.clone(), &first.id).await;
        }
    }
}

pub(crate) async fn load_campaign_participants(state: AppState, campaign_id: &str) {
    // A request may only start for the campaign that is still selected.
    if !state
        .admin
        .selected_campaign
        .lock_ref()
        .as_ref()
        .is_some_and(|campaign| campaign.id == campaign_id)
    {
        return;
    }

    // The marker scopes both keyed reconciliation and live-field carry-over.
    // Never let equal ornament numbers make rows from different campaigns match.
    if *state.admin.campaign_participants_for.lock_ref() != campaign_id {
        state.admin.campaign_participants.lock_mut().clear();
        state
            .admin
            .campaign_participants_for
            .set(campaign_id.to_owned());
        state
            .admin
            .campaign_participants_status
            .set(Remote::Loading);
    }

    let selected_phase = state
        .admin
        .selected_campaign
        .lock_ref()
        .as_ref()
        .filter(|campaign| campaign.id == campaign_id)
        .map(|campaign| campaign.phase);
    let listed_phase = state
        .admin
        .campaigns
        .lock_ref()
        .iter()
        .find(|campaign| campaign.id == campaign_id)
        .map(|campaign| campaign.phase.get());
    if selected_phase.or(listed_phase) == Some(CampaignPhase::Voting) {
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

    // Discard both success and failure from a campaign that is no longer selected.
    let still_current = || {
        state
            .admin
            .selected_campaign
            .lock_ref()
            .as_ref()
            .is_some_and(|campaign| campaign.id == campaign_id)
            && *state.admin.campaign_participants_for.lock_ref() == campaign_id
    };
    if !still_current() {
        return;
    }

    let fetched = match fetched {
        Ok(items) => items,
        Err(error) => {
            let previous =
                std::mem::take(&mut *state.admin.campaign_participants_status.lock_mut());
            state
                .admin
                .campaign_participants_status
                .set(previous.with_error(error.to_string()));
            set_note(
                &state,
                format!("Не удалось обновить участников кампании: {error}. {STALE_DATA_NOTE}."),
            );
            return;
        }
    };

    // Preserve online/filling only within this campaign's own keyed rows.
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
    let campaign_id = {
        let selected = state.admin.selected_campaign.lock_ref();
        (*selected).as_ref().map(|campaign| campaign.id.clone())
    };
    if let Some(campaign_id) = campaign_id {
        load_campaign_participants(state, &campaign_id).await;
    }
}

/// Загружает страницу «Ссылки». `notify = false` для фонового обновления: ошибка
/// сохраняет прежний снимок и не засоряет уведомления.
pub(crate) async fn load_campaign_links(state: AppState, campaign_id: &str, notify: bool) {
    if state.admin.campaign_links.lock_ref().data().is_none() {
        state.admin.campaign_links.set(Remote::Loading);
    }
    let result = crate::api::admin::campaign_links(campaign_id).await;
    // Ответ чужой кампании (администратор успел переключиться) отбрасывается.
    if *state.admin.campaign_links_for.lock_ref() != campaign_id {
        return;
    }
    match result {
        Ok(links) => state.admin.campaign_links.set(Remote::Ready {
            data: links,
            stale_error: None,
        }),
        Err(error) => {
            let message = error.to_string();
            let previous = std::mem::take(&mut *state.admin.campaign_links.lock_mut());
            state
                .admin
                .campaign_links
                .set(previous.with_error(message.clone()));
            if notify {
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
    let result = get_json::<CampaignSummary>("/api/campaign").await;
    if let Some(summary) =
        crate::util::report(&state, "Не удалось загрузить параметры кампании", result)
    {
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
        apply_like, carry_over, merge_greetings, merge_phase_greetings, reconcile_campaigns,
        should_apply_phase_response, sync_keyed, toggled, upsert,
    };
    use congratis_api_types::{campaigns::CampaignAdminItem, greetings::Greeting};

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
    fn apply_like_updates_only_the_matching_greeting() {
        let mut items = vec![greeting(1, "one"), greeting(2, "two")];
        let response = congratis_api_types::greetings::LikeResponse {
            liked: true,
            like_count: 4,
        };

        apply_like(&mut items, 2, &response);

        assert_eq!(items[0].like_count, 0);
        assert!(!items[0].liked_by_me);
        assert_eq!(items[1].like_count, 4);
        assert!(items[1].liked_by_me);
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

    #[test]
    fn upsert_preserves_likes_for_existing_greeting_and_sorts_new_items() {
        let mut items = vec![greeting(2, "old")];
        items[0].like_count = 9;
        items[0].liked_by_me = true;

        upsert(&mut items, greeting(2, "updated"));
        upsert(&mut items, greeting(1, "first"));
        upsert(&mut items, greeting(3, "last"));

        assert_eq!(
            items
                .iter()
                .map(|item| item.ornament_number)
                .collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
        assert_eq!(items[1].message, "updated");
        assert_eq!(items[1].like_count, 9);
        assert!(items[1].liked_by_me);
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    struct Presence {
        id: u8,
        online: bool,
    }

    #[test]
    fn carry_over_copies_only_matching_realtime_fields() {
        let old = vec![
            Presence {
                id: 1,
                online: true,
            },
            Presence {
                id: 2,
                online: true,
            },
        ];
        let fresh = vec![
            Presence {
                id: 2,
                online: false,
            },
            Presence {
                id: 3,
                online: false,
            },
        ];

        let merged = carry_over(
            fresh,
            &old,
            |item| item.id,
            |item, previous| {
                item.online = previous.online;
            },
        );

        assert!(merged[0].online);
        assert!(!merged[1].online);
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

    fn campaign(id: &str, name: &str, online_count: usize) -> CampaignAdminItem {
        CampaignAdminItem {
            id: id.to_owned(),
            name: name.to_owned(),
            created_at: 0,
            participant_count: 10,
            submitted_count: 2,
            phase: congratis_api_types::campaigns::CampaignPhase::Writing,
            online_count,
        }
    }

    #[test]
    fn reconcile_campaigns_uses_fresh_server_counts_and_reports_no_change() {
        let previous = vec![campaign("a", "Alpha", 4)];
        let result = reconcile_campaigns(&previous, vec![campaign("a", "Alpha", 0)], None);

        assert_eq!(result.items, vec![campaign("a", "Alpha", 0)]);
        assert_eq!(result.selected, None);
        assert!(!result.changed);
    }

    #[test]
    fn reconcile_campaigns_updates_selected_campaign_from_fresh_snapshot() {
        let previous = vec![campaign("a", "Old name", 1)];
        let selected = previous[0].clone();
        let result = reconcile_campaigns(
            &previous,
            vec![campaign("a", "New name", 3)],
            Some(&selected),
        );

        assert_eq!(result.selected, Some(campaign("a", "New name", 1)));
        assert_eq!(result.items[0].online_count, 3);
        assert!(result.changed);
    }

    #[test]
    fn reconcile_campaigns_keeps_selection_when_selected_item_is_absent() {
        let previous = vec![campaign("a", "Alpha", 0)];
        let selected = campaign("removed", "Removed campaign", 0);
        let result =
            reconcile_campaigns(&previous, vec![campaign("b", "Beta", 0)], Some(&selected));

        assert_eq!(result.selected, Some(selected));
        assert!(result.changed);
    }
}
