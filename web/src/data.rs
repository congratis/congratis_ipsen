//! Загрузка данных с сервера и лайки.

use crate::api::{get_json, post_json};
use crate::avatars::preload_avatar_images;
use crate::models::{
    CampaignAdminItem, CampaignSummary, LeaderboardEntry, LikeResponse, Participant,
};
use crate::prelude::*;
use crate::state::AppState;
use crate::util::set_note;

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
            let mut greetings = state.greetings.get_cloned();
            if let Some(greeting) = greetings
                .iter_mut()
                .find(|item| item.ornament_number == ornament_number)
            {
                greeting.like_count = result.like_count;
                greeting.liked_by_me = result.liked;
            }
            state.greetings.set(greetings);
            if let Ok(entries) = get_json::<Vec<LeaderboardEntry>>("/api/leaderboard").await {
                state.leaderboard.set(entries);
            }
        }
        Err(error) => set_note(&state, format!("Не удалось сохранить лайк: {error}")),
    }
}

pub(crate) async fn load_greetings(state: AppState) {
    match get_json::<Vec<Greeting>>("/api/greetings").await {
        Ok(mut items) => {
            // Preserve committed SSE updates that may arrive while this snapshot is in flight.
            for greeting in state.greetings.get_cloned() {
                if !items
                    .iter()
                    .any(|item| item.ornament_number == greeting.ornament_number)
                {
                    items.push(greeting);
                }
            }
            items.sort_by_key(|greeting| greeting.ornament_number);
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
pub(crate) async fn load_participants(state: AppState) {
    match get_json::<Vec<Participant>>("/api/admin/participants").await {
        Ok(mut items) => {
            let previous = state.admin.participants.get_cloned().unwrap_or_default();
            for item in &mut items {
                if let Some(old) = previous
                    .iter()
                    .find(|old| old.ornament_number == item.ornament_number)
                {
                    item.online = old.online;
                    item.filling = old.filling;
                }
            }
            state.admin.participants.set(Some(items));
        }
        Err(error) => set_note(&state, format!("Не удалось загрузить участников: {error}")),
    }
}

pub(crate) async fn load_campaigns(state: AppState) {
    match get_json::<Vec<CampaignAdminItem>>("/api/admin/campaigns").await {
        Ok(mut items) => {
            let previous = state.admin.campaigns.get_cloned().unwrap_or_default();
            for item in &mut items {
                if let Some(old) = previous.iter().find(|old| old.id == item.id) {
                    item.online_count = old.online_count;
                }
            }
            if let Some(selected) = state.admin.selected_campaign.get_cloned() {
                if let Some(updated) = items.iter().find(|item| item.id == selected.id) {
                    state.admin.selected_campaign.set(Some(updated.clone()));
                }
            }
            state.admin.campaigns.set(Some(items));
        }
        Err(error) => {
            state.admin.campaigns.set(Some(Vec::new()));
            set_note(&state, format!("Не удалось загрузить кампании: {error}"));
        }
    }
}
pub(crate) async fn load_campaign_participants(state: AppState, campaign_id: &str) {
    let path = format!("/api/admin/campaigns/{campaign_id}/participants");
    match get_json::<Vec<Participant>>(&path).await {
        Ok(mut items) => {
            let previous = state
                .admin
                .campaign_participants
                .get_cloned()
                .unwrap_or_default();
            for item in &mut items {
                if let Some(old) = previous
                    .iter()
                    .find(|old| old.ornament_number == item.ornament_number)
                {
                    item.online = old.online;
                    item.filling = old.filling;
                }
            }
            state.admin.campaign_participants.set(Some(items));
        }
        Err(error) => set_note(
            &state,
            format!("Не удалось загрузить участников кампании: {error}"),
        ),
    }
}

pub(crate) async fn refresh_admin_participants(state: AppState) {
    load_participants(state.clone()).await;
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
    match get_json::<CampaignSummary>("/api/campaign").await {
        Ok(summary) => {
            state.campaign_count.set(summary.participant_count);
            state.submitted_count.set(summary.submitted_count);
            state.campaign_title.set(summary.campaign_name);
        }
        Err(error) => set_note(
            &state,
            format!("Не удалось загрузить параметры кампании: {error}"),
        ),
    }
}
