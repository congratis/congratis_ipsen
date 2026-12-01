//! Реалтайм через Server-Sent Events.

use crate::avatars::preload_avatar_images;
use crate::data::{
    load_campaign, load_greetings, refresh_leaderboard, refresh_selected, upsert,
};
use crate::models::{greeting_from_event, RealtimeGreeting};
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
            handlers: Vec::with_capacity(3),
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

fn parse_greeting(raw: &str) -> Option<(String, Greeting)> {
    serde_json::from_str::<RealtimeGreeting>(raw)
        .ok()
        .map(|event| {
            let campaign_id = event.campaign_id.clone();
            (campaign_id, greeting_from_event(event))
        })
}

fn reconcile(state: AppState) {
    spawn_local(async move {
        load_greetings(state.clone()).await;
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
        realtime: crate::state::RealtimeState {
            sse_connection: Rc::new(RefCell::new(None)),
            ..state.realtime.clone()
        },
        ..state.clone()
    };

    let greeting_state = callback_state.clone();
    subscription.listen("greeting", move |event: web_sys::Event| {
        if let Ok(message) = event.dyn_into::<MessageEvent>() {
            if let Some(raw) = message.data().as_string() {
                if let Some((campaign_id, greeting)) = parse_greeting(&raw) {
                    let is_admin = greeting_state
                        .user
                        .lock_ref()
                        .as_ref()
                        .is_some_and(|user| user.role.is_admin());
                    // The admin's public tree is the legacy campaign; named campaign
                    // greetings update only their own admin status lists.
                    if !is_admin || campaign_id == congratis_domain::LEGACY_CAMPAIGN_ID {
                        preload_avatar_images(std::slice::from_ref(&greeting));
                        let mut greetings = greeting_state.greetings.get_cloned();
                        upsert(&mut greetings, greeting);
                        greeting_state.submitted_count.set(greetings.len());
                        greeting_state.greetings.set(greetings);
                    }

                    let leaderboard_state = greeting_state.clone();
                    spawn_local(async move {
                        refresh_leaderboard(leaderboard_state).await;
                    });

                    if is_admin {
                        let state = greeting_state.clone();
                        spawn_local(async move {
                            refresh_selected(state).await;
                        });
                    }
                }
            }
        }
    });

    let resync_state = callback_state.clone();
    subscription.listen("resync", move |_: web_sys::Event| {
        reconcile(resync_state.clone());
    });

    // EventSource fires "open" both on initial connection and after reconnects.
    // Reconcile against the API so missed notifications cannot leave stale progress.
    let open_state = callback_state;
    subscription.listen("open", move |_: web_sys::Event| {
        reconcile(open_state.clone());
    });

    *state.realtime.sse_connection.borrow_mut() = Some(subscription);
}
