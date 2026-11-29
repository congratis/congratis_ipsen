//! Сессия: восстановление, сброс, приглашения.

use crate::api::{fetch_me, post_empty, post_json};
use crate::avatars::clear_avatar_preloads;
use crate::data::{load_campaign, load_campaigns, load_greetings, load_participants};
use crate::draft::restore_draft;
use crate::prelude::*;
use crate::presentation::clear_presentation_timeout;
use crate::realtime::presence::{connect_presence_events, disconnect_presence_events};
use crate::realtime::sse::{connect_events, disconnect_events};
use crate::state::AppState;
use crate::util::{set_note, trace};

pub(crate) async fn restore_session(state: &AppState, during_exchange: bool) -> Result<(), String> {
    let still_free = |state: &AppState| {
        (during_exchange || !state.exchanging.get()) && state.user.lock_ref().is_none()
    };

    let Some(user) = fetch_me().await? else {
        return Ok(());
    };
    if !still_free(state) {
        return Ok(());
    }

    if user.role == "participant" {
        restore_draft(state, &user.subject_id);
    }
    load_session_data(state.clone(), &user).await;

    // An invitation exchange or another session may have won while data was loading.
    if still_free(state) {
        state.user.set(Some(user));
    }
    Ok(())
}

/// Выход: серверный logout, затем сброс локального состояния и переход на главную.
pub(crate) fn logout(state: AppState) {
    let csrf = state.csrf();
    spawn_local(async move {
        match post_empty("/api/auth/logout", &csrf).await {
            Ok(()) => {
                reset_session_state(&state);
                routing::go_to_url("/");
            }
            Err(error) => set_note(&state, error),
        }
    });
}

pub(crate) fn reset_session_state(state: &AppState) {
    clear_avatar_preloads();
    disconnect_events(state);
    disconnect_presence_events(state);
    if let Some(audio) = state.presentation.audio.get_cloned() {
        let _ = audio.pause();
    }
    state.presentation.audio.set(None);

    if let Some(dialog) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("submission-dialog"))
    {
        dialog.remove();
    }

    state.user.set(None);
    clear_presentation_timeout(state);
    state.greetings.set(Vec::new());
    state.leaderboard.set(Vec::new());
    state.admin.participants.set(None);
    state.admin.campaigns.set(None);
    state.admin.selected_campaign.set(None);
    state.admin.campaign_participants.set(None);
    state.admin.campaign_invite_count.set("5".into());
    state.admin.campaign_name.set(String::new());
    state.campaign_title.set(String::new());
    state.campaign_count.set(0);
    state.submitted_count.set(0);
    state.realtime.online_count.set(0);
    state.selected.set(None);
    state.presentation.active.set(false);
    state.presentation.paused.set(false);
    state.presentation.music_playing.set(false);
    state.presentation.index.set(0);
    state.presentation.ornament.set(None);
    state.admin.invite_url.set(String::new());
    state.admin.invite_urls.set(Vec::new());
    state.submission.name.set(String::new());
    state.submission.first_name.set(String::new());
    state.submission.avatar_data_url.set(None);
    state.submission.message.set(String::new());
    state.admin.admin_name.set(String::new());
    state.admin.admin_password.set(String::new());
    state.admin.campaign_creating.set(false);
    state.submission.submitting.set(false);
    state.admin.logging_in.set(false);
    state.note.set(String::new());
}

pub(crate) async fn load_session_data(state: AppState, user: &User) {
    trace("data: loading campaign");
    load_campaign(state.clone()).await;
    trace("data: campaign loaded");
    load_greetings(state.clone()).await;
    trace("data: greetings loaded");
    if user.role == "admin" {
        load_participants(state.clone()).await;
        load_campaigns(state.clone()).await;
        trace("data: participants and campaigns loaded");
    }
    connect_events(state.clone());
    connect_presence_events(state);
    trace("data: SSE and presence WebSockets connected");
}

pub(crate) fn begin_invitation(state: AppState, token: String) {
    if state.exchanging.replace(true) {
        trace("invite: exchange skipped (already exchanging)");
        return;
    }

    spawn_local(async move {
        trace("invite: exchange started");
        let body = serde_json::json!({ "token": token });
        let result = post_json::<User>("/api/auth/participant/exchange", &body, None).await;

        // The invitation token is single-use and is no longer needed after the exchange attempt.
        // Always leave the invitation route so a failed exchange cannot be restarted by watch_routes.
        routing::replace_url("/");

        match result {
            Ok(user) => {
                trace("exchange ok");
                reset_session_state(&state);
                trace("session reset");
                restore_draft(&state, &user.subject_id);
                state.user.set(Some(user.clone()));
                trace("user set");
                load_session_data(state.clone(), &user).await;
                trace("data loaded");
            }
            Err(error) => {
                trace(&format!("exchange error: {error}"));
                set_note(
                    &state,
                    format!("Не удалось активировать приглашение: {error}"),
                );
                // Keep exchanging=true while restoring a pre-existing cookie session,
                // so the landing page is not rendered between the failed exchange and recovery.
                let _ = restore_session(&state, true).await;
                trace("error: session restore finished");
            }
        }
        state.auth_ready.set_neq(true);
        state.exchanging.set(false);
        trace("done");
    });
}
