use crate::{ApiError, AppState};
use axum::{
    extract::{Extension, State},
    http::StatusCode,
    Json,
};
use christmas_greetings::store::AuthSession;
use serde::Serialize;

#[derive(Serialize)]
pub(crate) struct LeaderboardEntry {
    display_name: String,
    avatar_url: Option<String>,
    like_count: usize,
}

pub(crate) async fn leaderboard(
    State(state): State<AppState>,
    Extension(session): Extension<AuthSession>,
) -> Result<Json<Vec<LeaderboardEntry>>, ApiError> {
    let campaign_id = session
        .campaign_id
        .as_deref()
        .unwrap_or(christmas_greetings::store::LEGACY_CAMPAIGN_ID);
    let mut entries: Vec<LeaderboardEntry> = state
        .store
        .list_campaign_greetings(campaign_id)
        .await
        .map_err(|error| {
            tracing::error!(?error, "leaderboard lookup failed");
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Не удалось загрузить рейтинг поздравлений",
            )
        })?
        .into_iter()
        .filter_map(|item| {
            Some(LeaderboardEntry {
                display_name: item.display_name?,
                avatar_url: item.avatar_filename.map(|name| format!("/avatars/{name}")),
                like_count: item.liked_by.len(),
            })
        })
        .collect();
    entries.sort_by(|a, b| {
        b.like_count
            .cmp(&a.like_count)
            .then_with(|| a.display_name.cmp(&b.display_name))
    });
    entries.truncate(5);
    Ok(Json(entries))
}
