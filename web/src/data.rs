//! Загрузка данных с сервера и лайки.

use crate::api::{get_json, post_json};
use crate::avatars::preload_avatar_images;
use crate::models::{
    CampaignAdminItem, CampaignSummary, LeaderboardEntry, LikeResponse, Participant,
};
use crate::prelude::*;
use crate::state::AppState;
use crate::util::set_note;
use std::collections::{BTreeMap, HashMap};

/// Объединяет серверный снимок и SSE-события, пришедшие во время запроса.
/// При совпадении ornament_number серверный снимок имеет приоритет.
pub(crate) fn merge_greetings(fetched: Vec<Greeting>, live: Vec<Greeting>) -> Vec<Greeting> {
    live.into_iter()
        .chain(fetched)
        .map(|greeting| (greeting.ornament_number, greeting))
        .collect::<BTreeMap<_, _>>()
        .into_values()
        .collect()
}

/// Добавляет или заменяет поздравление и возвращает список в порядке номеров шаров.
pub(crate) fn upsert(mut all: Vec<Greeting>, greeting: Greeting) -> Vec<Greeting> {
    all.retain(|item| item.ornament_number != greeting.ornament_number);
    all.push(greeting);
    all.sort_by_key(|item| item.ornament_number);
    all
}

/// Переносит выбранные realtime-поля со старого снимка на соответствующие свежие записи.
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

pub(crate) async fn toggle_greeting_like(state: AppState, ornament_number: i16) {
    let csrf = state.csrf();
    match post_json::<LikeResponse>(
        &format!("/api/greetings/{ornament_number}/like"),
        &serde_json::json!({}),
        Some(&csrf),
    )
    .await
    {
        Ok(result) => {
            if let Some(greeting) = state
                .greetings
                .lock_mut()
                .iter_mut()
                .find(|greeting| greeting.ornament_number == ornament_number)
            {
                greeting.like_count = result.like_count;
                greeting.liked_by_me = result.liked;
            }
            if let Ok(entries) = get_json::<Vec<LeaderboardEntry>>("/api/leaderboard").await {
                state.leaderboard.set(entries);
            }
        }
        Err(error) => set_note(&state, format!("Не удалось сохранить лайк: {error}")),
    }
}

pub(crate) async fn load_greetings(state: AppState) {
    match get_json::<Vec<Greeting>>("/api/greetings").await {
        Ok(items) => {
            // Preserve committed SSE updates that may arrive while this snapshot is in flight,
            // while letting the fetched snapshot win for duplicate ornament numbers.
            let items = merge_greetings(items, state.greetings.get_cloned());
            state.submitted_count.set(items.len());
            // Start image requests before the participant opens a filled ornament.
            preload_avatar_images(&items);
            state.greetings.set(items);
        }
        Err(error) => set_note(
            &state,
            format!("Не удалось загрузить поздравления: {error}"),
        ),
    }
}
pub(crate) async fn load_campaigns(state: AppState) {
    // Reconciliation runs after every SSE reconnect. Avoid emitting unchanged error
    // signals: their subscribers rebuild DOM even when there is no visible state change.
    state.admin.campaigns_error.set_neq(None);
    state.admin.campaigns_error_hidden.set_neq(false);
    match get_json::<Vec<CampaignAdminItem>>("/api/admin/campaigns").await {
        Ok(items) => {
            let first_load = state.admin.campaigns.lock_ref().is_none();
            let previous = state.admin.campaigns.get_cloned().unwrap_or_default();
            let items = carry_over(
                items,
                &previous,
                |item| item.id.clone(),
                |item, old| {
                    item.online_count = old.online_count;
                },
            );
            if let Some(selected) = state.admin.selected_campaign.get_cloned() {
                if let Some(updated) = items.iter().find(|item| item.id == selected.id) {
                    if &selected != updated {
                        state.admin.selected_campaign.set(Some(updated.clone()));
                    }
                }
            }
            // SSE reconnects reconcile this endpoint frequently. Do not rebuild the
            // campaign sidebar when the server returned an identical snapshot: besides
            // wasting DOM work, replacing cards can invalidate focus and active menus.
            let campaigns_changed =
                first_load || previous.len() != items.len() || previous != items;
            let first = items.first().cloned();
            if campaigns_changed {
                state.admin.campaigns.set(Some(items));
            }
            // Как в макете: при первой загрузке сразу открыта первая кампания (системная — такая же).
            if first_load && state.admin.selected_campaign.lock_ref().is_none() {
                if let Some(first) = first {
                    state.admin.selected_campaign.set(Some(first.clone()));
                    load_campaign_participants(state.clone(), &first.id).await;
                }
            }
        }
        Err(error) => {
            state.admin.campaigns_error.set(Some(error.to_string()));
            state.admin.campaigns_error_hidden.set(false);
            set_note(&state, format!("Не удалось обновить кампании: {error}. Показаны последние загруженные данные; они могут быть устаревшими."));
        }
    }
}
pub(crate) async fn load_campaign_participants(state: AppState, campaign_id: &str) {
    state.admin.participants_error.set_neq(None);
    state.admin.participants_error_hidden.set_neq(false);
    let path = format!("/api/admin/campaigns/{campaign_id}/participants");
    match get_json::<Vec<Participant>>(&path).await {
        Ok(items) => {
            let previous = state
                .admin
                .campaign_participants
                .get_cloned()
                .unwrap_or_default();
            let items = carry_over(
                items,
                &previous,
                |item| item.ornament_number,
                |item, old| {
                    item.online = old.online;
                    item.filling = old.filling;
                },
            );
            state.admin.campaign_participants.set(Some(items));
        }
        Err(error) => {
            state.admin.participants_error.set(Some(error.to_string()));
            state.admin.participants_error_hidden.set(false);
            set_note(
                &state,
                format!("Не удалось обновить участников кампании: {error}. Показаны последние загруженные данные; они могут быть устаревшими."),
            );
        }
    }
}

pub(crate) async fn refresh_admin_participants(state: AppState) {
    load_campaigns(state.clone()).await;
    if let Some(campaign_id) = state
        .admin
        .selected_campaign
        .lock_ref()
        .as_ref()
        .map(|campaign| campaign.id.clone())
    {
        load_campaign_participants(state.clone(), &campaign_id).await;
    }
}

pub(crate) async fn load_campaign(state: AppState) {
    let result = get_json::<CampaignSummary>("/api/campaign").await;
    if let Some(summary) =
        crate::util::report(&state, "Не удалось загрузить параметры кампании", result)
    {
        state.campaign_count.set_neq(summary.participant_count);
        state.submitted_count.set_neq(summary.submitted_count);
        state.campaign_title.set_neq(summary.campaign_name);
    }
}

#[cfg(test)]
mod reducer_tests {
    use super::{carry_over, merge_greetings, reconcile_campaigns, upsert};
    use congratis_api_types::{campaigns::CampaignAdminItem, greetings::Greeting};

    fn greeting(number: i16, message: &str) -> Greeting {
        Greeting {
            ornament_number: number,
            display_name: format!("Participant {number}"),
            surname: String::new(),
            first_name: String::new(),
            avatar_url: None,
            message: message.to_owned(),
            like_count: 0,
            liked_by_me: false,
        }
    }

    #[test]
    fn merge_greetings_keeps_live_only_items_and_prefers_fetched_duplicates() {
        let merged = merge_greetings(
            vec![greeting(2, "snapshot"), greeting(3, "new")],
            vec![greeting(1, "live"), greeting(2, "stale")],
        );

        assert_eq!(
            merged
                .iter()
                .map(|item| item.ornament_number)
                .collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
        assert_eq!(merged[1].message, "snapshot");
    }

    #[test]
    fn upsert_replaces_same_number_and_sorts() {
        let all = vec![greeting(3, "three"), greeting(1, "one"), greeting(2, "old")];
        let updated = upsert(all, greeting(2, "new"));

        assert_eq!(
            updated
                .iter()
                .map(|item| item.ornament_number)
                .collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
        assert_eq!(updated[1].message, "new");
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
    fn campaign(id: &str, name: &str, online_count: usize) -> CampaignAdminItem {
        CampaignAdminItem {
            id: id.to_owned(),
            name: name.to_owned(),
            created_at: 0,
            participant_count: 10,
            submitted_count: 2,
            online_count,
        }
    }

    #[test]
    fn reconcile_campaigns_preserves_realtime_counts_and_reports_no_change() {
        let previous = vec![campaign("a", "Alpha", 4)];
        let result = reconcile_campaigns(
            &previous,
            vec![campaign("a", "Alpha", 0)],
            None,
        );

        assert_eq!(result.items, previous);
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

        assert_eq!(result.selected, Some(result.items[0].clone()));
        assert_eq!(result.items[0].online_count, 1);
        assert!(result.changed);
    }

    #[test]
    fn reconcile_campaigns_keeps_selection_when_selected_item_is_absent() {
        let previous = vec![campaign("a", "Alpha", 0)];
        let selected = campaign("removed", "Removed campaign", 0);
        let result = reconcile_campaigns(&previous, vec![campaign("b", "Beta", 0)], Some(&selected));

        assert_eq!(result.selected, Some(selected));
        assert!(result.changed);
    }

}
