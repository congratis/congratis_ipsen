//! Сессия: восстановление, сброс, приглашения.

use crate::api::{fetch_me, post_empty, post_json, ApiError};
use crate::avatars::clear_avatar_preloads;
use crate::data::{load_campaign, load_campaigns, load_greetings};
use crate::draft::restore_draft;
use crate::prelude::*;
use crate::presentation::clear_presentation_timeout;
use crate::realtime::presence::{connect_presence_events, disconnect_presence_events};
use crate::realtime::sse::connect_events;
use crate::state::AppState;
use crate::util::{set_note, trace};

pub(crate) async fn restore_session(
    state: &AppState,
    during_exchange: bool,
) -> Result<(), ApiError> {
    let still_free = |state: &AppState| {
        (during_exchange || !state.exchanging.get()) && state.user.lock_ref().is_none()
    };

    let Some(user) = fetch_me().await? else {
        return Ok(());
    };
    if !still_free(state) {
        return Ok(());
    }

    if user.role.is_participant() {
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
    state.realtime.sse_connection.borrow_mut().take();
    disconnect_presence_events(state);
    if let Some(audio) = state.presentation.audio.get_cloned() {
        let _ = audio.pause();
    }
    state.presentation.audio.set(None);

    // Unlike dialogs managed by Dominator/child_signal, the submission dialog
    // is created imperatively in submission_form.rs and appended with append_dom.
    // It has no reactive owner to remove it on session changes, so this explicit
    // removal is safe and prevents a stale form from surviving logout/session swap.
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
    state.campaign_title.set(String::new());
    state.campaign_count.set(0);
    state.submitted_count.set(0);
    state.selected.set(None);
    state.presentation.reset_for_session();
    state.admin.reset_for_session();
    state.submission.reset_for_session();
    state.realtime.reset_for_session();
    state.note.set(String::new());
}

pub(crate) async fn load_session_data(state: AppState, user: &User) {
    trace("data: loading campaign");
    load_campaign(state.clone()).await;
    trace("data: campaign loaded");
    load_greetings(state.clone()).await;
    trace("data: greetings loaded");
    if user.role.is_admin() {
        load_campaigns(state.clone()).await;
        trace("data: campaigns loaded");
    }
    connect_events(state.clone());
    connect_presence_events(state);
    trace("data: SSE and presence WebSockets connected");
}

async fn exchange_invitation(token: String) -> Result<User, ApiError> {
    let body = serde_json::json!({ "token": token });
    post_json::<User>("/api/auth/participant/exchange", &body, None).await
}

async fn accept_invitation_session(state: AppState, user: User) {
    reset_session_state(&state);
    restore_draft(&state, &user.subject_id);
    state.user.set(Some(user.clone()));
    load_session_data(state, &user).await;
}

pub(crate) fn begin_invitation(state: AppState, token: String) {
    if state.exchanging.replace(true) {
        trace("invite: exchange skipped (already exchanging)");
        return;
    }

    spawn_local(async move {
        trace("invite: exchange started");
        let result = exchange_invitation(token).await;

        // The invitation token is single-use and is no longer needed after the exchange attempt.
        // Always leave the invitation route so a failed exchange cannot be restarted by watch_routes.
        routing::replace_url("/");

        match result {
            Ok(user) => {
                trace("exchange ok");
                accept_invitation_session(state.clone(), user).await;
                trace("invitation session accepted");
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
