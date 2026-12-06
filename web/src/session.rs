//! Authentication state machine and session lifecycle.

use crate::api::{fetch_me, post_empty, post_json, ApiError};
use crate::auth_flow::{exchange_outcome, ExchangeOutcome};
use crate::avatars::clear_avatar_preloads;
use crate::data::{
    load_activity, load_campaign, load_campaigns, load_greetings, should_load_campaign_summary,
};
use crate::draft::restore_draft;
use crate::prelude::*;
use crate::realtime::presence::disconnect_presence_events;
use crate::realtime::sse::connect_events;
use crate::state::{AppState, Auth, Session};
use crate::util::{set_note, trace};

/// One driver owns the idempotent /api/me restore. Changing Auth away from
/// Restoring drops only this GET future; non-idempotent POSTs use app_tasks.
pub(crate) fn start_auth_driver(state: AppState) {
    let restore_state = state.clone();
    let driver = state
        .auth
        .signal_cloned()
        .map(|auth| matches!(auth, Auth::Restoring))
        .dedupe()
        .map_future(move |is_restoring| {
            let state = restore_state.clone();
            async move {
                if !is_restoring || !matches!(state.auth.get_cloned(), Auth::Restoring) {
                    return;
                }

                match fetch_me().await {
                    Ok(Some(user)) if matches!(state.auth.get_cloned(), Auth::Restoring) => {
                        install_session(&state, user)
                    }
                    Ok(Some(_)) | Ok(None) => {
                        if matches!(state.auth.get_cloned(), Auth::Restoring) {
                            state.auth.set(Auth::Anonymous);
                        }
                    }
                    Err(ApiError::SessionReplaced) => {
                        if matches!(state.auth.get_cloned(), Auth::Restoring) {
                            set_note(&state, ApiError::SessionReplaced);
                            state.auth.set(Auth::Anonymous);
                        }
                    }
                    Err(error) => {
                        if matches!(state.auth.get_cloned(), Auth::Restoring) {
                            set_note(&state, format!("Не удалось проверить сессию: {error}"));
                            state.auth.set(Auth::Anonymous);
                        }
                    }
                }
            }
        })
        .for_each(|_| async {});
    state.app_tasks.clone().spawn(driver);
}

/// The single entry point for installing an authenticated session.
fn install_session(state: &AppState, user: User) {
    if state.current_session().is_some() {
        reset_session_state(state);
    }
    if user.role.is_participant() {
        restore_draft(state, &user.subject_id);
    }
    let session = Rc::new(Session::new(user));
    state.auth.set(Auth::Authenticated(session.clone()));
    start_session_data(state, session);
}

/// Applies an admin login response through the auth state machine.
pub(crate) fn complete_admin_login(state: &AppState, user: User) {
    if state.auth.lock_ref().is_exchanging() {
        // The POST may have won the browser's cookie race; reconcile after exchange.
        state.mark_auth_reconcile();
        return;
    }
    set_note(state, "");
    install_session(state, user);
}

/// Reconcile the cookie after an ambiguous auth POST response. The GET is
/// app-scoped and its result is applied only if the Auth snapshot is unchanged.
pub(crate) fn reconcile_cookie_after_auth_post(state: &AppState) {
    let auth_snapshot = state.auth.get_cloned();
    if auth_snapshot.is_exchanging() {
        state.mark_auth_reconcile();
        return;
    }
    let previous = auth_snapshot.session();
    let current = state.clone();
    current.app_tasks.clone().spawn(async move {
        let result = fetch_me().await;
        let auth_is_current = auth_snapshot.is_same_transition(&current.auth.get_cloned());
        if !auth_is_current {
            return;
        }

        match result {
            Ok(Some(user)) => {
                let same_session = previous
                    .as_ref()
                    .is_some_and(|session| session.matches_user(&user));
                if !same_session {
                    install_session(&current, user);
                }
            }
            Ok(None) => {
                if previous.is_some() {
                    reset_session_state(&current);
                }
                current.auth.set(Auth::Anonymous);
            }
            Err(ApiError::SessionReplaced) => {
                if let Some(session) = previous {
                    crate::realtime::presence::mark_session_ended(&current, &session);
                }
                set_note(&current, ApiError::SessionReplaced);
            }
            Err(error) => set_note(&current, error),
        }
    });
}

/// Clears the ended session and returns to the appropriate login entry point.
pub(crate) fn restart_login(state: AppState) {
    let is_admin = state
        .current_session()
        .is_some_and(|session| session.user.role.is_admin());
    reset_session_state(&state);
    state.auth.set(Auth::Anonymous);
    routing::go_to_url(if is_admin { "/#/admin" } else { "/" });
}

/// A 401 from logout means the server-side session is already absent.
fn logout_unauthorized_is_complete(error: &ApiError) -> bool {
    matches!(
        error,
        ApiError::Unauthorized | ApiError::UnauthorizedMessage(_)
    )
}

/// Logout is a server mutation, so its waiter belongs to the application lifetime.
/// A result arriving during Exchanging marks reconciliation instead of interrupting it.
pub(crate) fn logout(state: AppState) {
    // A logout cannot begin while an invitation exchange is already in flight.
    // The session handle also lets the completion prove it still owns the UI.
    let session = match state.auth.get_cloned() {
        Auth::Authenticated(session) => session,
        // Never start a second auth mutation while an invitation exchange owns the cookie.
        Auth::Exchanging { .. } | Auth::Restoring | Auth::Anonymous => return,
    };

    // A replaced/ended session cannot authenticate a logout POST. Finish the local
    // logout immediately so the still-mounted toolbar cannot become a dead control.
    if session.ended.get().is_some() {
        reset_session_state(&state);
        state.auth.set(Auth::Anonymous);
        routing::go_to_url("/");
        return;
    }

    let csrf = session.user.csrf_token.clone();
    state.app_tasks.clone().spawn(async move {
        match post_empty("/api/auth/logout", &csrf).await {
            Ok(()) if state.auth.lock_ref().is_exchanging() => {
                state.mark_auth_reconcile();
            }
            Ok(()) if state.is_authenticated_session(&session) => {
                reset_session_state(&state);
                state.auth.set(Auth::Anonymous);
                routing::go_to_url("/");
            }
            Ok(()) => {
                // A different auth transition won while logout was pending. The
                // cookie in the browser is authoritative; never clear a newer UI
                // session based solely on this older POST's completion.
                reconcile_cookie_after_auth_post(&state);
            }
            Err(error) if state.auth.lock_ref().is_exchanging() => {
                // Even an unreadable POST response may have applied Set-Cookie.
                state.mark_auth_reconcile();
                if !matches!(
                    &error,
                    ApiError::Unauthorized
                        | ApiError::UnauthorizedMessage(_)
                        | ApiError::SessionReplaced
                ) {
                    set_note(&state, error);
                }
            }
            Err(error) if error.is_ambiguous() => {
                reconcile_cookie_after_auth_post(&state);
                set_note(&state, error);
            }
            Err(error)
                if logout_unauthorized_is_complete(&error)
                    && state.is_authenticated_session(&session) =>
            {
                // A 401 means the server no longer recognizes this cookie: logout
                // is already effective, even if the client still held stale auth state.
                reset_session_state(&state);
                state.auth.set(Auth::Anonymous);
                routing::go_to_url("/");
            }
            Err(error) if state.is_authenticated_session(&session) => {
                if matches!(&error, ApiError::SessionReplaced) {
                    crate::realtime::presence::mark_session_ended(&state, &session);
                }
                set_note(&state, error);
            }
            Err(error) => {
                // Even an auth error can race a newer cookie-setting POST. If this
                // logout no longer owns the active Session, reconcile instead of
                // either ending or silently retaining whichever session is visible.
                reconcile_cookie_after_auth_post(&state);
                if !matches!(
                    &error,
                    ApiError::Unauthorized
                        | ApiError::UnauthorizedMessage(_)
                        | ApiError::SessionReplaced
                ) {
                    set_note(&state, error);
                }
            }
        }
    });
}

/// Clears data and tasks owned by the previous authenticated session.
/// Auth itself is changed by the state-machine transition that called this.
pub(crate) fn reset_session_state(state: &AppState) {
    state.session_tasks.cancel_all();
    clear_avatar_preloads();
    state.realtime.sse_connection.borrow_mut().take();
    disconnect_presence_events(state);
    if let Some(audio) = state.presentation.audio.get_cloned() {
        let _ = audio.pause();
    }
    state.presentation.audio.set(None);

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
    state.dialog_return_focus.set(None);
    state.dialog_fallback_focus.set(None);
    state.note.set(String::new());
    state
        .note_revision
        .set(state.note_revision.get().wrapping_add(1));
}

/// Session data requests are cancellable GET work and therefore belong to session_tasks.
fn start_session_data(state: &AppState, session: Rc<Session>) {
    let task_state = state.clone();
    state.session_tasks.spawn(async move {
        load_session_data_inner(task_state, session).await;
    });
}

async fn load_session_data_inner(state: AppState, session: Rc<Session>) {
    let is_admin = session.user.role.is_admin();
    if should_load_campaign_summary(is_admin) {
        trace("data: loading campaign");
        load_campaign(state.clone()).await;
        trace("data: campaign loaded");
    }
    load_greetings(state.clone()).await;
    load_activity(state.clone()).await;
    trace("data: greetings and activity loaded");
    if is_admin {
        load_campaigns(state.clone()).await;
        trace("data: campaigns loaded");
    }
    connect_events(state, session);
    trace("data: SSE connected");
}

async fn exchange_invitation(token: String) -> Result<User, ApiError> {
    let body = serde_json::json!({ "token": token });
    post_json::<User>("/api/auth/participant/exchange", &body, None).await
}

/// Restore the retained session before marking it ended. The presence guard only
/// accepts the currently authenticated session, never an Exchanging snapshot.
fn restore_replaced_session(state: &AppState, session: Rc<Session>) {
    state.auth.set(Auth::Authenticated(session.clone()));
    crate::realtime::presence::mark_session_ended(state, &session);
}

pub(crate) fn begin_invitation(state: AppState, token: String) {
    let current = state.auth.get_cloned();
    if current.is_exchanging() {
        trace("invite: exchange skipped (already exchanging)");
        return;
    }

    let ticket = state.next_auth_ticket.get().wrapping_add(1);
    state.next_auth_ticket.set(ticket);
    let previous = current.session();
    state.auth.set(Auth::Exchanging {
        ticket,
        previous,
        reconcile: false,
    });

    // The transaction and its Set-Cookie response must outlive auth transitions.
    state.app_tasks.clone().spawn(async move {
        trace("invite: exchange started");
        let result = exchange_invitation(token.clone()).await;

        let current_url = web_sys::window()
            .and_then(|window| window.location().href().ok())
            .unwrap_or_default();
        if crate::route::Route::from_url(&current_url) == crate::route::Route::Invitation(token) {
            routing::replace_url("/");
        }

        let (previous, reconcile) = match state.auth.get_cloned() {
            Auth::Exchanging {
                ticket: active_ticket,
                previous,
                reconcile,
            } if active_ticket == ticket => (previous, reconcile),
            // The POST has already reached the server. If its local state was
            // superseded, trust the cookie through a fresh idempotent /api/me.
            _ => {
                state.auth.set(Auth::Restoring);
                return;
            }
        };

        // Network/decoding/server failures are ambiguous: the transaction may
        // have committed and the browser may already have applied Set-Cookie.
        // Reconcile those cases even when an older session was being preserved.
        let outcome = exchange_outcome(previous.as_deref(), reconcile, &result);

        if outcome == ExchangeOutcome::Reconcile {
            loop {
                // Clear the flag before each GET. Any further auth POST result that
                // arrives while /api/me is pending sets it again and forces another
                // read, so this GET cannot race past a later Set-Cookie.
                state.auth.set(Auth::Exchanging {
                    ticket,
                    previous: previous.clone(),
                    reconcile: false,
                });
                let result = fetch_me().await;
                let changed_again = matches!(
                    state.auth.get_cloned(),
                    Auth::Exchanging {
                        ticket: active_ticket,
                        reconcile: true,
                        ..
                    } if active_ticket == ticket
                );
                if changed_again {
                    continue;
                }

                match result {
                    Ok(Some(user)) => {
                        let same_session = previous
                            .as_ref()
                            .is_some_and(|session| session.matches_user(&user));
                        if same_session {
                            if let Some(session) = previous.clone() {
                                state.auth.set(Auth::Authenticated(session));
                            }
                        } else {
                            install_session(&state, user);
                        }
                    }
                    Ok(None) => {
                        if previous.is_some() {
                            reset_session_state(&state);
                        }
                        state.auth.set(Auth::Anonymous);
                    }
                    Err(ApiError::SessionReplaced) => {
                        if let Some(session) = previous.clone() {
                            restore_replaced_session(&state, session);
                        } else {
                            state.auth.set(Auth::Anonymous);
                        }
                        set_note(&state, ApiError::SessionReplaced);
                    }
                    Err(error) => {
                        set_note(&state, error);
                        if let Some(session) = previous.clone() {
                            state.auth.set(Auth::Authenticated(session));
                        } else {
                            state.auth.set(Auth::Restoring);
                        }
                    }
                }
                break;
            }
            return;
        }

        match (outcome, result) {
            (ExchangeOutcome::Install, Ok(user)) => {
                trace("exchange ok");
                install_session(&state, user);
                trace("invitation session accepted");
            }
            (ExchangeOutcome::KeepPrevious, Err(error)) => {
                trace(&format!("exchange error: {error}"));
                set_note(&state, format!("Не удалось войти по приглашению: {error}"));
                let Some(session) = previous else {
                    unreachable!("KeepPrevious requires a previous session");
                };
                state.auth.set(Auth::Authenticated(session));
            }
            (ExchangeOutcome::Restore, Err(error)) => {
                trace(&format!("exchange error: {error}"));
                set_note(&state, format!("Не удалось войти по приглашению: {error}"));
                state.auth.set(Auth::Restoring);
            }
            (outcome, result) => {
                unreachable!("exchange outcome {outcome:?} does not match result: {result:?}");
            }
        }
        trace("done");
    });
}

#[cfg(test)]
mod logout_tests {
    use super::logout_unauthorized_is_complete;
    use crate::api::ApiError;

    #[test]
    fn unauthorized_logout_is_already_complete() {
        assert!(logout_unauthorized_is_complete(&ApiError::Unauthorized));
        assert!(logout_unauthorized_is_complete(
            &ApiError::UnauthorizedMessage("Сессия истекла".into())
        ));
    }

    #[test]
    fn other_logout_errors_are_not_treated_as_success() {
        assert!(!logout_unauthorized_is_complete(&ApiError::Network));
        assert!(!logout_unauthorized_is_complete(&ApiError::SessionReplaced));
    }
}

#[cfg(test)]
mod session_transition_tests {
    use super::restore_replaced_session;
    use crate::prelude::User;
    use crate::state::{AppState, Auth, EndReason, Session};
    use congratis_api_types::auth::Role;
    use std::rc::Rc;

    #[test]
    fn replaced_session_is_marked_after_exchange_restores_authenticated_state() {
        let state = AppState::new();
        let session = Rc::new(Session::new(User {
            subject_id: "participant".into(),
            role: Role::Participant,
            csrf_token: "csrf".into(),
        }));
        state.auth.set(Auth::Exchanging {
            ticket: 1,
            previous: Some(session.clone()),
            reconcile: false,
        });

        // The guard intentionally refuses to end a session while Auth is Exchanging.
        crate::realtime::presence::mark_session_ended(&state, &session);
        assert_eq!(session.ended.get(), None);

        restore_replaced_session(&state, session.clone());

        assert!(matches!(
            state.auth.get_cloned(),
            Auth::Authenticated(current) if Rc::ptr_eq(&current, &session)
        ));
        assert_eq!(session.ended.get(), Some(EndReason::Replaced));
    }
}
