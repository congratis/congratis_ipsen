//! Онлайн-присутствие через WebSocket.

use crate::prelude::*;
use crate::state::{AppState, Remote};

pub(crate) struct PresenceConnection {
    pub(crate) socket: WebSocket,
    pub(crate) _message_handler: Closure<dyn FnMut(MessageEvent)>,
    pub(crate) _close_handler: Closure<dyn FnMut(web_sys::Event)>,
}

pub(crate) fn disconnect_presence_events(state: &AppState) {
    let Some(connection) = state.realtime.presence_connection.borrow_mut().take() else {
        return;
    };
    connection.socket.set_onmessage(None);
    connection.socket.set_onclose(None);
    let _ = connection.socket.close();
}

fn apply_presence_update(state: &AppState, value: serde_json::Value) {
    let kind = value
        .get("kind")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    if let Some(count) = value.get("online_count").and_then(|v| v.as_u64()) {
        if kind == "count"
            || value.get("campaign_id").and_then(|v| v.as_str())
                == Some(congratis_domain::LEGACY_CAMPAIGN_ID)
        {
            state.realtime.online_count.set(count as usize);
        }
    }
    if kind != "presence" {
        return;
    }
    let campaign_id = value
        .get("campaign_id")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    let number = value
        .get("ornament_number")
        .and_then(|v| v.as_i64())
        .unwrap_or_default() as i16;
    let online = value
        .get("online")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let filling = value
        .get("filling")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    if state
        .admin
        .selected_campaign
        .lock_ref()
        .as_ref()
        .is_some_and(|campaign| campaign.id == campaign_id)
    {
        if let Remote::Ready {
            mut data,
            stale_error,
        } = state.admin.campaign_participants.get_cloned()
        {
            if let Some(item) = data.iter_mut().find(|item| item.ornament_number == number) {
                item.online = online;
                item.filling = filling;
            }
            state
                .admin
                .campaign_participants
                .set(Remote::Ready { data, stale_error });
        }
    }
    let online_count = value
        .get("online_count")
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as usize;
    if let Remote::Ready {
        mut data,
        stale_error,
    } = state.admin.campaigns.get_cloned()
    {
        if let Some(item) = data.iter_mut().find(|item| item.id == campaign_id) {
            item.online_count = online_count;
        }
        state
            .admin
            .campaigns
            .set(Remote::Ready { data, stale_error });
    }
    if let Some(mut selected) = state.admin.selected_campaign.get_cloned() {
        if selected.id == campaign_id {
            selected.online_count = online_count;
            state.admin.selected_campaign.set(Some(selected));
        }
    }
}

pub(crate) fn connect_presence_events(state: AppState) {
    disconnect_presence_events(&state);
    let Some(window) = web_sys::window() else {
        return;
    };
    let Ok(protocol) = window.location().protocol() else {
        return;
    };
    let Ok(host) = window.location().host() else {
        return;
    };
    let scheme = if protocol == "https:" { "wss:" } else { "ws:" };
    let url = format!("{scheme}//{host}/api/presence");
    let Ok(socket) = WebSocket::new(&url) else {
        return;
    };

    let message_state = state.clone();
    let message_handler = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
        if let Some(raw) = event.data().as_string() {
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(&raw) {
                apply_presence_update(&message_state, value);
            }
        }
    });
    socket.set_onmessage(Some(message_handler.as_ref().unchecked_ref()));

    let close_state = state.clone();
    let close_handler = Closure::<dyn FnMut(web_sys::Event)>::new(move |_: web_sys::Event| {
        let retry_state = close_state.clone();
        let callback = Closure::once_into_js(move || connect_presence_events(retry_state));
        if let Some(window) = web_sys::window() {
            let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(
                callback.unchecked_ref(),
                2500,
            );
        }
    });
    socket.set_onclose(Some(close_handler.as_ref().unchecked_ref()));
    *state.realtime.presence_connection.borrow_mut() = Some(PresenceConnection {
        socket,
        _message_handler: message_handler,
        _close_handler: close_handler,
    });
}

pub(crate) fn send_presence_activity(state: &AppState) {
    let now = js_sys::Date::now();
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
