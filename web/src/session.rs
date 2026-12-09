//! Authentication state machine and session lifecycle.

use crate::api::{fetch_me, post_empty, post_json, ApiError};
use crate::auth_flow::{resolve, Resolution};
use crate::avatars::clear_avatar_preloads;
use crate::data::{
    load_activity, load_campaign, load_campaigns, load_greetings, should_load_campaign_summary,
};
use crate::draft::restore_draft;
use crate::prelude::*;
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
                reset_session_state(&current);
                current.auth.set(Auth::Anonymous);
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
            Err(ApiError::SessionReplaced) if state.is_authenticated_session(&session) => {
                reset_session_state(&state);
                state.auth.set(Auth::Anonymous);
                set_note(&state, ApiError::SessionReplaced);
            }
            Err(error) if state.is_authenticated_session(&session) => {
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

/// Reconcile an SSE reconnect failure against the authoritative session API.
/// A valid cookie leaves the current Session untouched; only a confirmed 401 ends it.
pub(crate) async fn reconcile_sse_connection(state: AppState, session: Rc<Session>) {
    let result = fetch_me().await;
    let is_current = matches!(
        state.auth.get_cloned(),
        Auth::Authenticated(current) if Rc::ptr_eq(&current, &session)
    );
    if !is_current {
        return;
    }

    match result {
        Ok(Some(_)) => {}
        Ok(None) => {
            session.ended.set(Some(crate::state::EndReason::Expired));
            reset_session_state(&state);
            state.auth.set(Auth::Anonymous);
            set_note(&state, ApiError::Unauthorized);
        }
        Err(ApiError::SessionReplaced) => {
            session.ended.set(Some(crate::state::EndReason::Replaced));
            reset_session_state(&state);
            state.auth.set(Auth::Anonymous);
            set_note(&state, ApiError::SessionReplaced);
        }
        Err(error) => {
            set_note(&state, error);
            crate::realtime::sse::reopen_if_closed(state, session).await;
        }
    }
}

/// A targeted SSE revocation is only a hint: the cookie may already belong
/// to the replacement session in this browser. Confirm it once through /api/me.
pub(crate) async fn reconcile_revoked_session(state: AppState, session: Rc<Session>) {
    let result = fetch_me().await;
    let is_current = matches!(
        state.auth.get_cloned(),
        Auth::Authenticated(current) if Rc::ptr_eq(&current, &session)
    );
    if !is_current {
        return;
    }

    match result {
        Ok(Some(user)) => install_session(&state, user),
        Ok(None) => {
            session.ended.set(Some(crate::state::EndReason::Expired));
            reset_session_state(&state);
            state.auth.set(Auth::Anonymous);
            set_note(&state, ApiError::Unauthorized);
        }
        Err(ApiError::SessionReplaced) => {
            session.ended.set(Some(crate::state::EndReason::Replaced));
            reset_session_state(&state);
            state.auth.set(Auth::Anonymous);
            set_note(&state, ApiError::SessionReplaced);
        }
        Err(error) => {
            set_note(&state, error);
            crate::realtime::sse::reconnect_events(state, session);
        }
    }
}

/// Clears data and tasks owned by the previous authenticated session.
/// Auth itself is changed by the state-machine transition that called this.
pub(crate) fn reset_session_state(state: &AppState) {
    state.session_tasks.cancel_all();
    clear_avatar_preloads();
    state.realtime.sse_connection.borrow_mut().take();
    // Звук ставится на паузу в `PresentationState::reset_for_session`.
    state.reset_session_data();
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

/// Сообщает наблюдателю, что обмен приглашения принят. Вызывается после итогового
/// `Auth`, поэтому маршрут меняется уже при установленной сессии. URL здесь не трогаем.
fn mark_invitation_accepted(state: &AppState) {
    *state.invitation_accepted.lock_mut() += 1;
}

/// Apply the result of the latest cookie reconciliation GET for this exchange.
fn apply_invitation_reconciliation(
    state: &AppState,
    previous: Option<&Rc<Session>>,
    result: Result<Option<User>, ApiError>,
) {
    match result {
        Ok(Some(user)) => {
            let same_session = previous.is_some_and(|session| session.matches_user(&user));
            if same_session {
                if let Some(session) = previous.cloned() {
                    state.auth.set(Auth::Authenticated(session));
                }
            } else {
                install_session(state, user);
            }
            mark_invitation_accepted(state);
        }
        Ok(None) => {
            if previous.is_some() {
                reset_session_state(state);
            }
            state.auth.set(Auth::Anonymous);
        }
        Err(ApiError::SessionReplaced) => {
            if previous.is_some() {
                reset_session_state(state);
            }
            state.auth.set(Auth::Anonymous);
            set_note(state, ApiError::SessionReplaced);
        }
        Err(error) => {
            set_note(state, error);
            if let Some(session) = previous.cloned() {
                state.auth.set(Auth::Authenticated(session));
            } else {
                state.auth.set(Auth::Restoring);
            }
        }
    }
}

/// Each reconciliation generation owns one cancellable GET. A newer auth mutation
/// changes the generation and map_future drops the stale request before starting
/// the replacement; leaving this ticket's Exchanging state cancels it as well.
fn watch_invitation_reconciliation(state: AppState, ticket: Rc<()>, previous: Option<Rc<Session>>) {
    let request_state = state.clone();
    let signal_ticket = ticket.clone();
    let result_ticket = ticket.clone();
    let reconcile = state
        .auth
        .signal_cloned()
        .map(move |auth| match auth {
            Auth::Exchanging {
                ticket: active_ticket,
                reconcile: true,
                reconcile_revision,
                ..
            } if Rc::ptr_eq(&active_ticket, &signal_ticket) => Some(reconcile_revision),
            _ => None,
        })
        .dedupe()
        .map_future(move |revision| {
            let state = request_state.clone();
            let previous = previous.clone();
            let ticket = result_ticket.clone();
            async move {
                let Some(revision) = revision else {
                    return;
                };

                trace("invite: reconciling cookie");
                let result = fetch_me().await;
                let is_current = matches!(
                    state.auth.get_cloned(),
                    Auth::Exchanging {
                        ticket: active_ticket,
                        reconcile: true,
                        reconcile_revision: active_revision,
                        ..
                    } if active_revision == revision && Rc::ptr_eq(&active_ticket, &ticket)
                );
                if is_current {
                    apply_invitation_reconciliation(&state, previous.as_ref(), result);
                }
            }
        })
        .for_each(|_| async {});

    state.app_tasks.clone().spawn(reconcile);
}

pub(crate) fn begin_invitation(state: AppState, token: String) {
    let current = state.auth.get_cloned();
    if current.is_exchanging() {
        trace("invite: exchange skipped (already exchanging)");
        return;
    }
    set_note(&state, "");

    // Identity token, not a counter: the POST is non-interruptible, so stale
    // responses must be compared without owning or cancelling the request.
    let ticket = Rc::new(());
    let previous = current.session();
    state.auth.set(Auth::Exchanging {
        ticket: ticket.clone(),
        previous: previous.clone(),
        reconcile: false,
        reconcile_revision: 0,
    });

    // The transaction and its Set-Cookie response must outlive auth transitions.
    state.app_tasks.clone().spawn(async move {
        trace("invite: exchange started");
        let result = exchange_invitation(token).await;

        let (previous, reconcile) = match state.auth.get_cloned() {
            Auth::Exchanging {
                ticket: active_ticket,
                previous,
                reconcile,
                ..
            } if Rc::ptr_eq(&active_ticket, &ticket) => (previous, reconcile),
            // The POST has already reached the server. If its local state was
            // superseded, trust the cookie through a fresh idempotent /api/me.
            _ => {
                state.auth.set(Auth::Restoring);
                return;
            }
        };

        let resolution = resolve(previous.as_deref(), reconcile, result);
        match resolution {
            Resolution::Install(user) => {
                trace("exchange ok");
                install_session(&state, user);
                mark_invitation_accepted(&state);
                trace("invitation session accepted");
            }
            Resolution::KeepPrevious(session, error) => {
                trace(&format!("exchange error: {error}"));
                set_note(&state, format!("Не удалось войти по приглашению: {error}"));
                state.auth.set(Auth::Authenticated(session));
            }
            Resolution::Restore(error) => {
                trace(&format!("exchange error: {error}"));
                set_note(&state, format!("Не удалось войти по приглашению: {error}"));
                state.auth.set(Auth::Restoring);
            }
            Resolution::Reconcile => {
                watch_invitation_reconciliation(state.clone(), ticket, previous);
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
    use super::apply_invitation_reconciliation;
    use crate::api::ApiError;
    use crate::prelude::User;
    use crate::state::{AppState, Auth, Session};
    use congratis_api_types::auth::Role;
    use std::rc::Rc;

    #[test]
    fn confirmed_replacement_during_invitation_reconciliation_returns_to_anonymous() {
        let state = AppState::new();
        let session = Rc::new(Session::new(User {
            subject_id: "participant".into(),
            role: Role::Participant,
            csrf_token: "csrf".into(),
        }));
        state.auth.set(Auth::Exchanging {
            ticket: Rc::new(()),
            previous: Some(session.clone()),
            reconcile: true,
            reconcile_revision: 1,
        });

        apply_invitation_reconciliation(&state, Some(&session), Err(ApiError::SessionReplaced));

        assert!(matches!(state.auth.get_cloned(), Auth::Anonymous));
    }
}
