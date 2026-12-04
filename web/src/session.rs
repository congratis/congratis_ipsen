//! Сессия: восстановление, сброс, приглашения.

use crate::api::{fetch_me, post_empty, post_json, ApiError};
use crate::avatars::clear_avatar_preloads;
use crate::data::{
    load_activity, load_campaign, load_campaigns, load_greetings, should_load_campaign_summary,
};
use crate::draft::restore_draft;
use crate::prelude::*;
use crate::realtime::presence::disconnect_presence_events;
use crate::realtime::sse::connect_events;
use crate::state::AppState;
use crate::util::{set_note, trace};

pub(crate) async fn restore_session(
    state: &AppState,
    during_exchange: bool,
) -> Result<(), ApiError> {
    // A delayed startup restore must never invalidate a session that an invitation
    // exchange has already installed. Failed exchanges opt in explicitly via
    // during_exchange so they can recover the pre-existing cookie session.
    if !during_exchange && (state.exchanging.get() || state.user.lock_ref().is_some()) {
        return Ok(());
    }

    let revision = state.session_revision.get().wrapping_add(1);
    state.session_revision.set(revision);

    let still_free = |state: &AppState| {
        state.session_revision.get() == revision
            && (during_exchange || !state.exchanging.get())
            && state.user.lock_ref().is_none()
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

    // Authentication is established by /api/me. Render the authenticated route
    // immediately; campaign/feed/SSE initialization must not keep the app on
    // its startup loading screen.
    state.user.set(Some(user.clone()));
    let state = state.clone();
    spawn_local(async move {
        load_session_data(state, &user).await;
    });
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
    state
        .session_revision
        .set(state.session_revision.get().wrapping_add(1));
    clear_avatar_preloads();
    state.realtime.sse_connection.borrow_mut().take();
    disconnect_presence_events(state);
    if let Some(audio) = state.presentation.audio.get_cloned() {
        let _ = audio.pause();
    }
    state.presentation.audio.set(None);

    state.user.set(None);
    state.greetings.lock_mut().clear();
    state.greetings_status.set(crate::state::Remote::Loading);
    state.activity.set(Vec::new());
    state.greetings_projection.set(None);
    state.pending_likes.lock_mut().clear();
    state.leaderboard.set(Vec::new());
    state.campaign_title.set(String::new());
    state.campaign_count.set(0);
    state.submitted_count.set(0);
    state.active_dialog.set(None);
    state.presentation.reset_for_session();
    state.admin.reset_for_session();
    state.submission.reset_for_session();
    state.realtime.reset_for_session();
    state.note.set(String::new());
    state
        .note_revision
        .set(state.note_revision.get().wrapping_add(1));
}

pub(crate) async fn load_session_data(state: AppState, user: &User) {
    let revision = state.session_revision.get();
    let guarded_state = state.clone();
    let user = user.clone();
    let _ = state
        .session_revision
        .signal()
        .map_future(move |current| {
            let state = guarded_state.clone();
            let user = user.clone();
            async move {
                if current == revision {
                    load_session_data_inner(state, &user).await;
                }
            }
        })
        .to_future()
        .await;
}

async fn load_session_data_inner(state: AppState, user: &User) {
    if should_load_campaign_summary(user.role.is_admin()) {
        trace("data: loading campaign");
        load_campaign(state.clone()).await;
        trace("data: campaign loaded");
    }
    load_greetings(state.clone()).await;
    load_activity(state.clone()).await;
    trace("data: greetings and activity loaded");
    if user.role.is_admin() {
        load_campaigns(state.clone()).await;
        trace("data: campaigns loaded");
    }
    connect_events(state, user.role.is_admin());
    trace("data: SSE connected");
}

async fn exchange_invitation(token: String) -> Result<User, ApiError> {
    let body = serde_json::json!({ "token": token });
    post_json::<User>("/api/auth/participant/exchange", &body, None).await
}

fn accept_invitation_session(state: AppState, user: User) {
    reset_session_state(&state);
    restore_draft(&state, &user.subject_id);
    state.user.set(Some(user.clone()));

    // Authentication is complete once the exchanged user is installed. Do not keep
    // the invitation route in its loading state while campaign/feed requests settle.
    spawn_local(async move {
        load_session_data(state, &user).await;
    });
}

pub(crate) fn begin_invitation(state: AppState, token: String) {
    if state.exchanging.replace(true) {
        trace("invite: exchange skipped (already exchanging)");
        return;
    }

    state
        .session_revision
        .set(state.session_revision.get().wrapping_add(1));

    spawn_local(async move {
        trace("invite: exchange started");
        let result = exchange_invitation(token).await;

        // The reusable invitation token stays in the URL fragment only until this exchange attempt.
        // Always leave the invitation route so a failed exchange cannot be restarted by watch_routes.
        routing::replace_url("/");

        match result {
            Ok(user) => {
                trace("exchange ok");
                accept_invitation_session(state.clone(), user);
                trace("invitation session accepted");
            }
            Err(error) => {
                trace(&format!("exchange error: {error}"));
                set_note(&state, format!("Не удалось войти по приглашению: {error}"));
                // Keep exchanging=true while restoring a pre-existing cookie session,
                // so the landing page is not rendered between the failed exchange and recovery.
                if let Err(restore_error) = restore_session(&state, true).await {
                    set_note(&state, restore_error);
                }
                trace("error: session restore finished");
            }
        }
        state.auth_ready.set_neq(true);
        state.exchanging.set(false);
        trace("done");
    });
}
