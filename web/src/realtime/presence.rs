//! Онлайн-присутствие через WebSocket.

use crate::prelude::*;
use crate::state::{AppState, Auth, Session};
use gloo_timers::future::TimeoutFuture;
use wasm_bindgen::JsValue;

const INITIAL_RECONNECT_DELAY_MS: u32 = 2_500;
const MAX_RECONNECT_DELAY_MS: u32 = 60_000;

fn next_presence_retry_delay(current: u32) -> u32 {
    current.saturating_mul(2).min(MAX_RECONNECT_DELAY_MS)
}

pub(crate) struct PresenceConnection {
    pub(crate) socket: WebSocket,
    _message_handler: Closure<dyn FnMut(MessageEvent)>,
    _open_handler: Closure<dyn FnMut(web_sys::Event)>,
    _close_handler: Closure<dyn FnMut(web_sys::Event)>,
    opened: Mutable<bool>,
    closed: Mutable<bool>,
}

impl Drop for PresenceConnection {
    fn drop(&mut self) {
        self.socket.set_onmessage(None);
        self.socket.set_onopen(None);
        self.socket.set_onclose(None);
        let _ = self.socket.close();
    }
}

fn close_presence_socket(state: &AppState) {
    if let Some(socket) = state.realtime.presence_socket.get_cloned() {
        let _ = socket.close();
    }
    state.realtime.presence_socket.set(None);
}

/// An application watcher starts exactly one reconnect loop in the active
/// Session's TaskScope. Leaving that scope cancels the socket and its backoff.
pub(crate) fn watch_presence_events(state: AppState) {
    let watcher_state = state.clone();
    let pipeline = state
        .auth
        .signal_cloned()
        .map(|auth| match auth {
            Auth::Authenticated(session) if session.ended.get().is_none() => {
                Some(Rc::as_ptr(&session) as usize)
            }
            Auth::Restoring
            | Auth::Exchanging { .. }
            | Auth::Anonymous
            | Auth::Authenticated(_) => None,
        })
        .dedupe()
        .for_each(move |session_id| {
            let state = watcher_state.clone();
            async move {
                // A changed auth identity ends all work owned by the previous Session.
                state.realtime.presence_tasks.cancel_all();
                close_presence_socket(&state);
                let Some(session_id) = session_id else {
                    return;
                };
                let session = state
                    .auth
                    .get_cloned()
                    .session()
                    .filter(|session| Rc::as_ptr(session) as usize == session_id);
                if let Some(session) = session {
                    state
                        .realtime
                        .presence_tasks
                        .clone()
                        .spawn(run_presence_loop(state.clone(), session));
                }
            }
        });
    state.app_tasks.clone().spawn(pipeline);
}
async fn run_presence_loop(state: AppState, session: Rc<Session>) {
    let mut retry_delay = INITIAL_RECONNECT_DELAY_MS;
    loop {
        if !state.is_authenticated_session(&session) {
            return;
        }
        let Some(connection) = connect_presence_events(&state) else {
            TimeoutFuture::new(retry_delay).await;
            retry_delay = next_presence_retry_delay(retry_delay);
            continue;
        };
        let socket = connection.socket.clone();
        state.realtime.presence_socket.set(Some(socket.clone()));
        let _ = connection.closed.signal().wait_for(true).await;
        let opened = connection.opened.get();
        let is_current_socket = state
            .realtime
            .presence_socket
            .get_cloned()
            .is_some_and(|active| {
                js_sys::Object::is(
                    active.unchecked_ref::<JsValue>(),
                    socket.unchecked_ref::<JsValue>(),
                )
            });
        if is_current_socket {
            state.realtime.presence_socket.set(None);
        }
        drop(connection);
        if !state.is_authenticated_session(&session) {
            return;
        }
        if opened {
            retry_delay = INITIAL_RECONNECT_DELAY_MS;
        }
        TimeoutFuture::new(retry_delay).await;
        retry_delay = next_presence_retry_delay(retry_delay);
    }
}

fn apply_presence_update(state: &AppState, message: PresenceMsg) {
    match message {
        PresenceMsg::Count { online_count } => {
            state.realtime.online_count.set_neq(online_count);
        }
        PresenceMsg::Presence {
            campaign_id,
            ornament_number,
            online,
            filling,
            online_count,
        } => {
            // Campaign counters have their own keyed signal. Do not mutate the
            // campaign snapshot: campaigns_panel can then preserve its existing DOM.
            let previous_count = state
                .admin
                .presence
                .campaign_online
                .lock_ref()
                .get(&campaign_id)
                .copied();
            if previous_count != Some(online_count) {
                state
                    .admin
                    .presence
                    .campaign_online
                    .lock_mut()
                    .insert_cloned(campaign_id.clone(), online_count);
            }

            // Update only the matching participant's live signals; keep the row object
            // and its DOM node stable across realtime presence messages.
            let selected_matches =
                state.admin.selected_id.get_cloned().as_deref() == Some(campaign_id.as_str());
            if selected_matches {
                if let Some(participant) = state
                    .admin
                    .campaign_participants
                    .lock_ref()
                    .iter()
                    .find(|item| item.ornament_number == ornament_number)
                {
                    participant.online.set_neq(online);
                    participant.filling.set_neq(filling);
                }
            }
        }
    }
}

fn connect_presence_events(state: &AppState) -> Option<PresenceConnection> {
    let window = web_sys::window()?;
    let protocol = window.location().protocol().ok()?;
    let host = window.location().host().ok()?;
    let scheme = if protocol == "https:" { "wss:" } else { "ws:" };
    let url = format!("{scheme}//{host}/api/presence");
    let socket = WebSocket::new(&url).ok()?;

    let message_state = state.clone();
    let message_handler = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
        if let Some(raw) = event.data().as_string() {
            match serde_json::from_str::<PresenceMsg>(&raw) {
                Ok(message) => apply_presence_update(&message_state, message),
                Err(error) => web_sys::console::warn_2(
                    &"Ignoring malformed presence message".into(),
                    &format!("{error}: {raw}").into(),
                ),
            }
        }
    });
    socket.set_onmessage(Some(message_handler.as_ref().unchecked_ref()));

    let opened = Mutable::new(false);
    let open_state = opened.clone();
    let open_handler = Closure::<dyn FnMut(web_sys::Event)>::new(move |_: web_sys::Event| {
        open_state.set(true);
    });
    socket.set_onopen(Some(open_handler.as_ref().unchecked_ref()));

    let closed = Mutable::new(false);
    let close_state = closed.clone();
    let close_handler = Closure::<dyn FnMut(web_sys::Event)>::new(move |_: web_sys::Event| {
        close_state.set(true);
    });
    socket.set_onclose(Some(close_handler.as_ref().unchecked_ref()));

    Some(PresenceConnection {
        socket,
        _message_handler: message_handler,
        _open_handler: open_handler,
        _close_handler: close_handler,
        opened,
        closed,
    })
}
/// Marks only the exact active Session as ended and stops its presence socket.
pub(crate) fn mark_session_ended_for_handles(
    auth: &Mutable<Auth>,
    presence_socket: &Mutable<Option<WebSocket>>,
    presence_tasks: &crate::util::TaskScope,
    session: &Rc<Session>,
    reason: crate::state::EndReason,
) {
    let is_current = matches!(
        auth.get_cloned(),
        Auth::Authenticated(current)
            if Rc::ptr_eq(&current, session) && current.ended.get().is_none()
    );
    if is_current {
        presence_tasks.cancel_all();
        session.ended.set(Some(reason));
        if let Some(socket) = presence_socket.get_cloned() {
            let _ = socket.close();
        }
        presence_socket.set(None);
    }
}

fn mark_session_ended_with_reason(
    state: &AppState,
    session: &Rc<Session>,
    reason: crate::state::EndReason,
) {
    mark_session_ended_for_handles(
        &state.auth,
        &state.realtime.presence_socket,
        &state.realtime.presence_tasks,
        session,
        reason,
    );
}

pub(crate) fn mark_session_ended(state: &AppState, session: &Rc<Session>) {
    mark_session_ended_with_reason(state, session, crate::state::EndReason::Replaced);
}

pub(crate) fn mark_session_expired(state: &AppState, session: &Rc<Session>) {
    mark_session_ended_with_reason(state, session, crate::state::EndReason::Expired);
}

pub(crate) fn send_presence_activity(state: &AppState) {
    let now = crate::presentation::now();
    if now - state.realtime.presence_activity_at.get() < 2000.0 {
        return;
    }
    if let Some(socket) = state.realtime.presence_socket.get_cloned() {
        if socket.ready_state() == WebSocket::OPEN
            && socket.send_with_str(r#"{"type":"activity"}"#).is_ok()
        {
            state.realtime.presence_activity_at.set(now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        next_presence_retry_delay, PresenceMsg, INITIAL_RECONNECT_DELAY_MS, MAX_RECONNECT_DELAY_MS,
    };

    #[test]
    fn reconnect_delay_grows_exponentially_and_is_capped() {
        assert_eq!(next_presence_retry_delay(INITIAL_RECONNECT_DELAY_MS), 5_000);
        assert_eq!(next_presence_retry_delay(5_000), 10_000);
        assert_eq!(next_presence_retry_delay(30_000), MAX_RECONNECT_DELAY_MS);
        assert_eq!(
            next_presence_retry_delay(MAX_RECONNECT_DELAY_MS),
            MAX_RECONNECT_DELAY_MS
        );
    }

    #[test]
    fn presence_protocol_deserializes_both_message_variants() {
        let count: PresenceMsg =
            serde_json::from_str(r#"{"kind":"count","online_count":7}"#).unwrap();
        assert_eq!(count, PresenceMsg::Count { online_count: 7 });

        let presence: PresenceMsg = serde_json::from_str(
            r#"{"kind":"presence","campaign_id":"campaign-a","ornament_number":12,"online":true,"online_count":3}"#,
        )
        .unwrap();
        assert_eq!(
            presence,
            PresenceMsg::Presence {
                campaign_id: "campaign-a".into(),
                ornament_number: 12,
                online: true,
                filling: false,
                online_count: 3,
            }
        );
    }

    #[test]
    fn presence_protocol_rejects_missing_required_fields_and_unknown_kinds() {
        assert!(serde_json::from_str::<PresenceMsg>(
            r#"{"kind":"presence","campaign_id":"campaign-a","ornament_number":12,"online_count":3}"#
        )
        .is_err());
        assert!(
            serde_json::from_str::<PresenceMsg>(r#"{"kind":"unexpected","online_count":3}"#)
                .is_err()
        );
        assert!(serde_json::from_str::<PresenceMsg>(
            r#"{"kind":"presence","campaign_id":"campaign-a","ornament_number":12,"online":true,"fillingg":true,"online_count":3}"#
        )
        .is_err());
    }
}
