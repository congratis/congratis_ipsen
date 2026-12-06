//! Онлайн-присутствие через WebSocket.

use crate::prelude::*;
use crate::state::{AppState, Auth, Session};
use gloo_timers::callback::Timeout;

const INITIAL_RECONNECT_DELAY_MS: u32 = 2_500;
const MAX_RECONNECT_DELAY_MS: u32 = 60_000;

fn next_presence_retry_delay(current: u32) -> u32 {
    current.saturating_mul(2).min(MAX_RECONNECT_DELAY_MS)
}

pub(crate) struct PresenceConnection {
    pub(crate) socket: WebSocket,
    pub(crate) _message_handler: Closure<dyn FnMut(MessageEvent)>,
    pub(crate) _open_handler: Closure<dyn FnMut(web_sys::Event)>,
    pub(crate) _close_handler: Closure<dyn FnMut(web_sys::Event)>,
}

fn disconnect_presence_socket(state: &AppState) {
    let Some(connection) = state.realtime.presence_connection.borrow_mut().take() else {
        return;
    };
    connection.socket.set_onmessage(None);
    connection.socket.set_onopen(None);
    connection.socket.set_onclose(None);
    let _ = connection.socket.close();
}

pub(crate) fn disconnect_presence_events(state: &AppState) {
    // Dropping Timeout cancels a pending retry instead of leaving a detached timer alive.
    state
        .realtime
        .presence_reconnect_timeout
        .borrow_mut()
        .take();
    *state.realtime.presence_retry_delay_ms.borrow_mut() = INITIAL_RECONNECT_DELAY_MS;
    disconnect_presence_socket(state);
}

fn schedule_presence_reconnect(state: AppState) {
    if state.authenticated_session().is_none()
        || state.realtime.presence_reconnect_timeout.borrow().is_some()
    {
        return;
    }

    let delay = {
        let mut next_delay = state.realtime.presence_retry_delay_ms.borrow_mut();
        let delay = *next_delay;
        *next_delay = next_presence_retry_delay(delay);
        delay
    };

    let retry_state = state.clone();
    let timeout = Timeout::new(delay, move || {
        retry_state
            .realtime
            .presence_reconnect_timeout
            .borrow_mut()
            .take();
        if retry_state.authenticated_session().is_some() {
            connect_presence_events(retry_state);
        }
    });
    *state.realtime.presence_reconnect_timeout.borrow_mut() = Some(timeout);
}

/// One lifetime-bound watcher owns the connection: logout/session reset cancels retries.
pub(crate) fn watch_presence_events(state: AppState) {
    state.app_tasks.clone().spawn(
        state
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
                let state = state.clone();
                async move {
                    if session_id.is_some() {
                        connect_presence_events(state);
                    } else {
                        disconnect_presence_events(&state);
                    }
                }
            }),
    );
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

pub(crate) fn connect_presence_events(state: AppState) {
    if state.authenticated_session().is_none() {
        disconnect_presence_events(&state);
        return;
    }
    disconnect_presence_socket(&state);
    let Some(window) = web_sys::window() else {
        schedule_presence_reconnect(state);
        return;
    };
    let Ok(protocol) = window.location().protocol() else {
        schedule_presence_reconnect(state);
        return;
    };
    let Ok(host) = window.location().host() else {
        schedule_presence_reconnect(state);
        return;
    };
    let scheme = if protocol == "https:" { "wss:" } else { "ws:" };
    let url = format!("{scheme}//{host}/api/presence");
    let Ok(socket) = WebSocket::new(&url) else {
        schedule_presence_reconnect(state);
        return;
    };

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

    let open_state = state.clone();
    let open_handler = Closure::<dyn FnMut(web_sys::Event)>::new(move |_: web_sys::Event| {
        *open_state.realtime.presence_retry_delay_ms.borrow_mut() = INITIAL_RECONNECT_DELAY_MS;
    });
    socket.set_onopen(Some(open_handler.as_ref().unchecked_ref()));

    let close_state = state.clone();
    let close_handler = Closure::<dyn FnMut(web_sys::Event)>::new(move |_: web_sys::Event| {
        schedule_presence_reconnect(close_state.clone());
    });
    socket.set_onclose(Some(close_handler.as_ref().unchecked_ref()));
    *state.realtime.presence_connection.borrow_mut() = Some(PresenceConnection {
        socket,
        _message_handler: message_handler,
        _open_handler: open_handler,
        _close_handler: close_handler,
    });
}

/// Marks only the exact active Session as ended and stops its presence socket.
fn mark_session_ended_with_reason(
    state: &AppState,
    session: &Rc<Session>,
    reason: crate::state::EndReason,
) {
    if state.is_authenticated_session(session) {
        session.ended.set(Some(reason));
        disconnect_presence_events(state);
    }
}

pub(crate) fn mark_session_ended(state: &AppState, session: &Rc<Session>) {
    mark_session_ended_with_reason(state, session, crate::state::EndReason::Replaced);
}

pub(crate) fn mark_session_expired(state: &AppState, session: &Rc<Session>) {
    mark_session_ended_with_reason(state, session, crate::state::EndReason::Expired);
}

pub(crate) fn send_presence_activity(state: &AppState) {
    let now = crate::presentation::now();
    let mut last_sent = state.realtime.presence_activity_at.borrow_mut();
    if now - *last_sent < 2000.0 {
        return;
    }
    if let Some(connection) = state.realtime.presence_connection.borrow().as_ref() {
        if connection.socket.ready_state() == WebSocket::OPEN
            && connection
                .socket
                .send_with_str(r#"{"type":"activity"}"#)
                .is_ok()
        {
            *last_sent = now;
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
