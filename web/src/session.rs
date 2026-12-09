//! Authentication state machine and session lifecycle.

use crate::api::{fetch_me, post_empty, post_json, ApiError};
use crate::auth_flow::{
    decide_cookie_sync, logout_cleared_cookie, logout_unauthorized_is_complete, resolve,
    sign_in_may_have_changed_cookie, CookieSync, ProbeTransition, Reopen, Resolution,
};
use crate::avatars::clear_avatar_preloads;
use crate::data::{
    load_activity, load_campaign, load_campaigns, load_greetings, should_load_campaign_summary,
};
use crate::draft::restore_draft;
use crate::prelude::*;
use crate::state::{AppState, Auth, Session, SessionId};
use crate::util::{set_note, trace, within, REQUEST_TIMEOUT_MS};
use futures_signals::signal::Signal;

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
    // Auth is the only thing changed here: what a session owns is started by
    // `start_session_driver` when the new session identity appears.
    state
        .auth
        .set(Auth::Authenticated(Rc::new(Session::new(user))));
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

/// What a cookie reconciliation says when the caller's POST left something to explain.
#[derive(Clone, Copy)]
struct ReconcileNotes {
    /// The reconciling `/api/me` itself failed (offline, timeout, server error).
    failed: fn(&ApiError) -> String,
    /// `/api/me` found the same session alive: the POST changed nothing.
    unchanged: Option<&'static str>,
    /// An identity adopted from the cookie also takes the tab off an invitation screen.
    /// True only where another tab changed the identity: the invitation this tab was
    /// waiting to confirm is no longer the browser's business.
    leaves_invitation_on_switch: bool,
}

fn describe_plainly(error: &ApiError) -> String {
    error.to_string()
}

fn describe_tab_sync_failure(error: &ApiError) -> String {
    format!("Не удалось обновить сессию после входа в другой вкладке: {error}")
}

impl ReconcileNotes {
    /// For POSTs whose failure needs no wording of their own (exchange, admin login).
    const PLAIN: Self = Self {
        failed: describe_plainly,
        unchanged: None,
        leaves_invitation_on_switch: false,
    };

    /// For a cookie that another tab of this browser has just changed.
    const OTHER_TAB: Self = Self {
        failed: describe_tab_sync_failure,
        unchanged: None,
        leaves_invitation_on_switch: true,
    };
}

/// Reconcile the cookie after an ambiguous auth POST response. The GET is
/// app-scoped and its result is applied only if the Auth snapshot is unchanged.
pub(crate) fn reconcile_cookie_after_auth_post(state: &AppState) {
    reconcile_cookie(state, ReconcileNotes::PLAIN);
}

/// Another tab of this browser has changed the cookie: ask the server who the browser
/// is now and make this tab show exactly that. One browser, one active identity.
/// The caller owns the future, so a newer announcement can drop this one in flight.
pub(crate) async fn sync_cookie_with_other_tab(state: AppState) {
    reconcile_cookie_now(state, ReconcileNotes::OTHER_TAB).await;
}

fn reconcile_cookie(state: &AppState, notes: ReconcileNotes) {
    let current = state.clone();
    state
        .app_tasks
        .clone()
        .spawn(reconcile_cookie_now(current, notes));
}

/// One cookie reconciliation: look, decide (`decide_cookie_sync`, pure), apply. The
/// answer is applied only if `Auth` is still the transition the question was asked in and
/// no later read of `/api/me` has been applied before it (`CookieReads`).
async fn reconcile_cookie_now(state: AppState, notes: ReconcileNotes) {
    let auth_snapshot = state.auth.get_cloned();
    if auth_snapshot.is_exchanging() {
        state.mark_auth_reconcile();
        return;
    }
    let read = state.cookie_reads.begin();
    let result = within(REQUEST_TIMEOUT_MS, fetch_me()).await;
    settle_cookie_read(&state, notes, &auth_snapshot, read, result);
}

/// The answer of one cookie read arrives: drop it if it is stale, otherwise decide and
/// apply. Synchronous and free of I/O, so the ordering of concurrent reads is testable.
fn settle_cookie_read(
    state: &AppState,
    notes: ReconcileNotes,
    asked_in: &Auth,
    read: u64,
    result: Result<Option<User>, ApiError>,
) {
    if !asked_in.is_same_transition(&state.auth.get_cloned()) {
        return;
    }
    // A failed check learned nothing about the cookie; it must not shut out an older read
    // that did.
    let informative = matches!(&result, Ok(_) | Err(ApiError::SessionReplaced));
    if !state.cookie_reads.accept(read, informative) {
        return;
    }
    let previous = asked_in.session();
    let sync = decide_cookie_sync(previous.as_deref(), result);
    apply_cookie_sync(state, notes, previous.is_some(), sync);
}

/// The single place where a cookie decision becomes effects.
fn apply_cookie_sync(state: &AppState, notes: ReconcileNotes, had_session: bool, sync: CookieSync) {
    match sync {
        CookieSync::Unchanged => {
            if let Some(note) = notes.unchanged {
                set_note(state, note);
            }
        }
        CookieSync::Switch(user) => {
            // Drops everything the previous identity owned, then shows the new one.
            install_session(state, user);
            if notes.leaves_invitation_on_switch {
                mark_invitation_accepted(state);
            }
        }
        CookieSync::SignedOut => {
            if had_session {
                reset_session_state(state);
            }
            state.auth.set(Auth::Anonymous);
        }
        CookieSync::Ended(error) => end_session_to_login(state, error),
        CookieSync::Failed(error) => set_note(state, (notes.failed)(&error)),
    }
}

/// Wording for a logout that did not happen, so the person is never left guessing
/// whether they are still signed in.
fn logout_failure_note(error: &ApiError) -> String {
    format!("Выход не выполнен. {error}")
}

const LOGOUT_NOT_CONFIRMED: &str = "Выход не выполнен. Попробуйте ещё раз.";

const LOGOUT_NOTES: ReconcileNotes = ReconcileNotes {
    failed: logout_failure_note,
    unchanged: Some(LOGOUT_NOT_CONFIRMED),
    leaves_invitation_on_switch: false,
};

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
    // One logout at a time: the control is disabled while this is true, and a stray
    // second activation (keyboard, double tap) is ignored here.
    if state.logout_pending.replace(true) {
        return;
    }

    let csrf = session.user.csrf_token.clone();
    state.app_tasks.clone().spawn(async move {
        let result = within(REQUEST_TIMEOUT_MS, post_empty("/api/auth/logout", &csrf)).await;
        // The browser has no session now, whatever this tab still shows: say so to the others.
        if logout_cleared_cookie(&result) {
            state.tabs.announce();
        }
        match result {
            Ok(()) if state.auth.lock_ref().is_exchanging() => {
                state.mark_auth_reconcile();
            }
            Ok(()) if state.holds_session(&session) => {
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
                if !error.ends_session() {
                    set_note(&state, logout_failure_note(&error));
                }
            }
            Err(error) if error.is_ambiguous() => {
                // Offline, silent or garbled: the server may or may not have revoked the
                // session. Ask it, and say in the meantime that nothing is confirmed. The
                // reconciliation replaces this note only if it learns something.
                set_note(&state, logout_failure_note(&error));
                reconcile_cookie(&state, LOGOUT_NOTES);
            }
            Err(error)
                if logout_unauthorized_is_complete(&error) && state.holds_session(&session) =>
            {
                // A 401 means the server no longer recognizes this cookie: logout
                // is already effective, even if the client still held stale auth state.
                reset_session_state(&state);
                state.auth.set(Auth::Anonymous);
                routing::go_to_url("/");
            }
            Err(ApiError::SessionReplaced) if state.holds_session(&session) => {
                end_session_to_login(&state, ApiError::SessionReplaced);
            }
            Err(error) if state.holds_session(&session) => {
                set_note(&state, logout_failure_note(&error));
            }
            Err(error) => {
                // Even an auth error can race a newer cookie-setting POST. If this
                // logout no longer owns the active Session, reconcile instead of
                // either ending or silently retaining whichever session is visible.
                reconcile_cookie_after_auth_post(&state);
                if !error.ends_session() {
                    set_note(&state, logout_failure_note(&error));
                }
            }
        }
        state.logout_pending.set(false);
    });
}

/// The one transition for a session that /api/me has confirmed dead: drop what the
/// session owned, return to the sign-in screen and say why. `Auth` is the only
/// record of the outcome; the retired `Session` is discarded, not written to.
pub(crate) fn end_session_to_login(state: &AppState, note: ApiError) {
    reset_session_state(state);
    state.auth.set(Auth::Anonymous);
    set_note(state, note);
}

/// The single place where a probe decision becomes effects. Everything that ends,
/// replaces or keeps the session is decided by the pure `decide_probe`; this only
/// carries it out. Returns how the transport should be recovered, if at all.
pub(crate) fn apply_probe(state: &AppState, transition: ProbeTransition) -> Option<Reopen> {
    match transition {
        ProbeTransition::Keep => None,
        ProbeTransition::Reinstall(user) => {
            install_session(state, user);
            None
        }
        ProbeTransition::End(note) => {
            end_session_to_login(state, note);
            None
        }
        ProbeTransition::Degraded { error, reopen } => {
            set_note(state, error);
            Some(reopen)
        }
    }
}

/// Clears data and tasks owned by the previous authenticated session.
/// Auth itself is changed by the state-machine transition that called this.
pub(crate) fn reset_session_state(state: &AppState) {
    // Cancels the session's run task too: its stream, reconciler and probe stop at once.
    state.session_tasks.cancel_all();
    clear_avatar_preloads();
    // Звук ставится на паузу в `PresentationState::reset_for_session`.
    state.reset_session_data();
}

/// Identity of the session `Auth` retains, one emission per change. A session stays the
/// same through an invitation exchange and through a failed one (which re-wraps it in a
/// new `Rc` with the same id), so neither restarts what it owns.
fn session_keys(auth: &Mutable<Auth>) -> impl Signal<Item = Option<SessionId>> + 'static {
    auth.signal_cloned()
        .map(|auth| auth.session().map(|session| session.id))
        .dedupe()
}

/// Starts what a session owns when its identity appears in `Auth`. Same idiom as the
/// presence watcher. The task lives in `session_tasks`, not in a signal combinator:
/// the loaders apply a successful response without checking the session, so they rely
/// on `reset_session_state` cancelling them synchronously, and dropping one tick later
/// on the next signal poll would leave a window for stale writes.
pub(crate) fn start_session_driver(state: AppState) {
    let driver_state = state.clone();
    let driver = session_keys(&state.auth).for_each(move |key| {
        let state = driver_state.clone();
        async move {
            let session = key.and_then(|key| {
                state
                    .auth
                    .get_cloned()
                    .session()
                    .filter(|session| session.id == key)
            });
            if let Some(session) = session {
                state
                    .session_tasks
                    .clone()
                    .spawn(run_session(state.clone(), session));
            }
        }
    });
    state.app_tasks.clone().spawn(driver);
}

/// A session's work for as long as it lives: load its data, then keep it fresh from
/// the server stream. Everything inside is cancellable, so one cancel ends it all.
async fn run_session(state: AppState, session: Rc<Session>) {
    load_session_data(&state, &session).await;
    trace("data: SSE connecting");
    crate::realtime::sse::run(state, session).await;
}

async fn load_session_data(state: &AppState, session: &Session) {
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
        // The browser's cookie may have changed hands, so every other tab must look again.
        if sign_in_may_have_changed_cookie(&result) {
            state.tabs.announce();
        }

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
    use super::{logout_failure_note, logout_unauthorized_is_complete, LOGOUT_NOTES};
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

    #[test]
    fn a_failed_logout_says_it_did_not_happen_and_why() {
        for error in [ApiError::Network, ApiError::Timeout, ApiError::Server] {
            let note = logout_failure_note(&error);
            assert!(note.starts_with("Выход не выполнен."), "{note}");
            assert!(note.ends_with(&error.to_string()), "{note}");
        }
    }

    #[test]
    fn reconciling_a_logout_explains_both_a_failed_probe_and_an_unchanged_session() {
        assert_eq!(
            (LOGOUT_NOTES.failed)(&ApiError::Network),
            logout_failure_note(&ApiError::Network)
        );
        assert_eq!(
            LOGOUT_NOTES.unchanged,
            Some("Выход не выполнен. Попробуйте ещё раз.")
        );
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

#[cfg(test)]
mod session_lifecycle_tests {
    use super::session_keys;
    use crate::prelude::{Mutable, User};
    use crate::state::{AppState, Auth, Session};
    use congratis_api_types::auth::Role;
    use futures_signals::signal::Signal;
    use std::pin::{pin, Pin};
    use std::rc::Rc;
    use std::task::{Context, Poll, Waker};

    fn session(subject_id: &str) -> Rc<Session> {
        Rc::new(Session::new(User {
            subject_id: subject_id.into(),
            role: Role::Participant,
            csrf_token: format!("csrf-{subject_id}"),
        }))
    }

    fn poll<S: Signal>(signal: Pin<&mut S>) -> Poll<Option<S::Item>> {
        signal.poll_change(&mut Context::from_waker(Waker::noop()))
    }

    fn exchanging(previous: Option<Rc<Session>>) -> Auth {
        Auth::Exchanging {
            ticket: Rc::new(()),
            previous,
            reconcile: false,
            reconcile_revision: 0,
        }
    }

    #[test]
    fn a_session_keeps_its_key_through_an_exchange_and_a_rewrap() {
        let first = session("participant");
        let auth = Mutable::new(Auth::Restoring);
        let mut keys = pin!(session_keys(&auth));
        assert_eq!(poll(keys.as_mut()), Poll::Ready(Some(None)));

        auth.set(Auth::Authenticated(first.clone()));
        assert_eq!(poll(keys.as_mut()), Poll::Ready(Some(Some(first.id))));

        // The session stays visible while an invitation exchange is pending.
        auth.set(exchanging(Some(first.clone())));
        assert_eq!(poll(keys.as_mut()), Poll::Pending);

        // A failed exchange re-wraps the same session in a new Rc: still the same key.
        auth.set(Auth::Authenticated(Rc::new((*first).clone())));
        assert_eq!(poll(keys.as_mut()), Poll::Pending);
    }

    #[test]
    fn a_new_session_or_no_session_is_a_new_key() {
        let first = session("participant");
        let second = session("participant");
        let auth = Mutable::new(Auth::Authenticated(first.clone()));
        let mut keys = pin!(session_keys(&auth));
        assert_eq!(poll(keys.as_mut()), Poll::Ready(Some(Some(first.id))));

        auth.set(Auth::Authenticated(second.clone()));
        assert_eq!(poll(keys.as_mut()), Poll::Ready(Some(Some(second.id))));

        auth.set(Auth::Anonymous);
        assert_eq!(poll(keys.as_mut()), Poll::Ready(Some(None)));

        // Leaving the session and the states without one are all "no session".
        auth.set(Auth::Restoring);
        assert_eq!(poll(keys.as_mut()), Poll::Pending);
        auth.set(exchanging(None));
        assert_eq!(poll(keys.as_mut()), Poll::Pending);
    }

    #[test]
    fn holds_session_follows_identity_not_the_rc() {
        let state = AppState::new();
        let held = session("participant");
        let other = session("participant");
        assert!(!state.holds_session(&held));

        state.auth.set(Auth::Authenticated(held.clone()));
        assert!(state.holds_session(&held));
        assert!(!state.holds_session(&other));

        state
            .auth
            .set(Auth::Authenticated(Rc::new((*held).clone())));
        assert!(
            state.holds_session(&held),
            "a re-wrapped session is the same session"
        );

        state.auth.set(exchanging(Some(held.clone())));
        assert!(
            !state.holds_session(&held),
            "an exchange in flight does not hold it"
        );
    }
}

#[cfg(test)]
mod cookie_read_order_tests {
    use super::{settle_cookie_read, ReconcileNotes};
    use crate::api::ApiError;
    use crate::prelude::User;
    use crate::state::{AppState, Auth};
    use congratis_api_types::auth::Role;

    fn admin(subject_id: &str) -> User {
        // An admin, so installing it does not touch the participant draft storage.
        User {
            subject_id: subject_id.into(),
            role: Role::Admin,
            csrf_token: format!("csrf-{subject_id}"),
        }
    }

    fn anonymous_tab() -> (AppState, Auth) {
        let state = AppState::new();
        state.auth.set(Auth::Anonymous);
        let asked_in = state.auth.get_cloned();
        (state, asked_in)
    }

    /// Two reads are in flight from independent sources; the server saw the earlier one
    /// while somebody was signed in and the later one after the sign-out. The answers
    /// arrive in the opposite order.
    #[test]
    fn an_older_answer_never_restores_an_identity_a_newer_read_found_gone() {
        let (state, asked_in) = anonymous_tab();
        let older = state.cookie_reads.begin();
        let newer = state.cookie_reads.begin();

        settle_cookie_read(&state, ReconcileNotes::OTHER_TAB, &asked_in, newer, Ok(None));
        settle_cookie_read(
            &state,
            ReconcileNotes::OTHER_TAB,
            &asked_in,
            older,
            Ok(Some(admin("gone"))),
        );

        assert!(matches!(state.auth.get_cloned(), Auth::Anonymous));
    }

    #[test]
    fn the_same_two_answers_in_send_order_end_signed_out() {
        let (state, asked_in) = anonymous_tab();
        let older = state.cookie_reads.begin();
        let newer = state.cookie_reads.begin();

        settle_cookie_read(
            &state,
            ReconcileNotes::OTHER_TAB,
            &asked_in,
            older,
            Ok(Some(admin("first"))),
        );
        // The first answer switched the tab; the second was asked in another transition.
        assert!(matches!(state.auth.get_cloned(), Auth::Authenticated(_)));
        settle_cookie_read(&state, ReconcileNotes::OTHER_TAB, &asked_in, newer, Ok(None));
        assert!(
            matches!(state.auth.get_cloned(), Auth::Authenticated(_)),
            "an answer asked in a transition that has passed is dropped by the Auth guard"
        );
    }

    #[test]
    fn a_failed_newer_read_does_not_shut_out_an_older_answer() {
        let (state, asked_in) = anonymous_tab();
        let older = state.cookie_reads.begin();
        let newer = state.cookie_reads.begin();

        settle_cookie_read(
            &state,
            ReconcileNotes::OTHER_TAB,
            &asked_in,
            newer,
            Err(ApiError::Network),
        );
        settle_cookie_read(
            &state,
            ReconcileNotes::OTHER_TAB,
            &asked_in,
            older,
            Ok(Some(admin("known"))),
        );

        assert!(matches!(state.auth.get_cloned(), Auth::Authenticated(_)));
    }

    #[test]
    fn reads_are_numbered_in_the_order_they_start() {
        let state = AppState::new();
        let first = state.cookie_reads.begin();
        let second = state.cookie_reads.begin();
        assert!(first < second);
        assert!(state.cookie_reads.accept(second, true));
        assert!(!state.cookie_reads.accept(first, true), "older than an applied read");
        assert!(state.cookie_reads.accept(second, true), "the applied read itself is fine");
    }
}
