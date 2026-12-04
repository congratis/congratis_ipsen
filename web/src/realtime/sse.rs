//! Реалтайм через Server-Sent Events.

use crate::api::{fetch_me, ApiError};
use crate::data::{
    load_activity, load_campaign, load_greetings, refresh_selected, should_load_campaign_summary,
};
use crate::prelude::*;
use crate::state::AppState;
use crate::util::set_note;
use wasm_bindgen::JsValue;

/// Обработчик события, удерживаемый до закрытия EventSource.
type EventHandler = (&'static str, Closure<dyn FnMut(web_sys::Event)>);

/// RAII-подписка: при освобождении снимает обработчики и закрывает EventSource.
pub(crate) struct Subscription {
    source: EventSource,
    handlers: Vec<EventHandler>,
}

impl Subscription {
    fn new(url: &str) -> Result<Self, JsValue> {
        Ok(Self {
            source: EventSource::new(url)?,
            handlers: Vec::with_capacity(5),
        })
    }

    fn listen(&mut self, event_name: &'static str, callback: impl FnMut(web_sys::Event) + 'static) {
        let handler = Closure::<dyn FnMut(web_sys::Event)>::new(callback);
        if self
            .source
            .add_event_listener_with_callback(event_name, handler.as_ref().unchecked_ref())
            .is_ok()
        {
            self.handlers.push((event_name, handler));
        }
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        for (event_name, handler) in &self.handlers {
            let _ = self
                .source
                .remove_event_listener_with_callback(event_name, handler.as_ref().unchecked_ref());
        }
        self.source.close();
    }
}

fn reconcile(state: AppState, is_admin: bool) {
    let revision = state.realtime.reconcile_revision.get().wrapping_add(1);
    state.realtime.reconcile_revision.set(revision);

    // map_future drops the in-flight reconciliation when a newer SSE event arrives.
    let revision_signal = state.realtime.reconcile_revision.clone();
    spawn_local(async move {
        let _ = revision_signal
            .signal()
            .map_future(move |current| {
                let state = state.clone();
                async move {
                    if current != revision {
                        return;
                    }
                    load_greetings(state.clone()).await;
                    load_activity(state.clone()).await;
                    if should_load_campaign_summary(is_admin) {
                        load_campaign(state).await;
                    } else {
                        refresh_selected(state).await;
                    }
                }
            })
            .to_future()
            .await;
    });
}

pub(crate) fn connect_events(state: AppState, is_admin: bool) {
    // Taking the previous subscription runs Drop before opening its replacement.
    state.realtime.sse_connection.borrow_mut().take();
    let Ok(mut subscription) = Subscription::new("/api/events") else {
        return;
    };

    // Event callbacks share application data but must not retain the subscription that owns them.
    let callback_state = AppState {
        realtime: crate::realtime::RealtimeState {
            sse_connection: Rc::new(RefCell::new(None)),
            ..state.realtime.clone()
        },
        ..state.clone()
    };

    // The event intentionally carries no greeting text or author details.
    // Reconcile from the phase-appropriate API projection instead of trusting SSE.
    let greeting_state = callback_state.clone();
    subscription.listen("greeting_submitted", move |_: web_sys::Event| {
        reconcile(greeting_state.clone(), is_admin);
    });

    let resync_state = callback_state.clone();
    subscription.listen("resync", move |_: web_sys::Event| {
        reconcile(resync_state.clone(), is_admin);
    });

    // A committed phase transition changes the participant projection and available controls.
    let phase_state = callback_state.clone();
    subscription.listen("phase_changed", move |_: web_sys::Event| {
        reconcile(phase_state.clone(), is_admin);
    });

    // A revoked session is not exposed by EventSource as a readable HTTP response.
    // Probe /api/me on connection errors so the previous device gets an explicit notice.
    let error_state = callback_state.clone();
    subscription.listen("error", move |_: web_sys::Event| {
        let state = error_state.clone();
        spawn_local(async move {
            if matches!(fetch_me().await, Err(ApiError::SessionReplaced)) {
                set_note(&state, ApiError::SessionReplaced);
            }
        });
    });

    // EventSource fires "open" both on initial connection and after reconnects.
    // Reconcile against the API so missed notifications cannot leave stale progress.
    let open_state = callback_state;
    subscription.listen("open", move |_: web_sys::Event| {
        reconcile(open_state.clone(), is_admin);
    });

    *state.realtime.sse_connection.borrow_mut() = Some(subscription);
}
