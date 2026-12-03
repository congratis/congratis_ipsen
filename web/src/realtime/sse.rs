//! Реалтайм через Server-Sent Events.

use crate::data::{load_activity, load_campaign, load_greetings, refresh_selected};
use crate::prelude::*;
use crate::state::AppState;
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
            handlers: Vec::with_capacity(4),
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

fn reconcile(state: AppState) {
    spawn_local(async move {
        load_greetings(state.clone()).await;
        load_activity(state.clone()).await;
        load_campaign(state.clone()).await;
        if state
            .user
            .lock_ref()
            .as_ref()
            .is_some_and(|user| user.role.is_admin())
        {
            refresh_selected(state).await;
        }
    });
}

pub(crate) fn connect_events(state: AppState) {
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
        reconcile(greeting_state.clone());
    });

    let resync_state = callback_state.clone();
    subscription.listen("resync", move |_: web_sys::Event| {
        reconcile(resync_state.clone());
    });

    // A committed phase transition changes the participant projection and available controls.
    let phase_state = callback_state.clone();
    subscription.listen("phase_changed", move |_: web_sys::Event| {
        reconcile(phase_state.clone());
    });

    // EventSource fires "open" both on initial connection and after reconnects.
    // Reconcile against the API so missed notifications cannot leave stale progress.
    let open_state = callback_state;
    subscription.listen("open", move |_: web_sys::Event| {
        reconcile(open_state.clone());
    });

    *state.realtime.sse_connection.borrow_mut() = Some(subscription);
}
