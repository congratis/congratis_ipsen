//! Реалтайм через Server-Sent Events.

use crate::avatars::preload_avatar_images;
use crate::data::{load_campaign, load_greetings, refresh_admin_participants};
use crate::models::RealtimeGreeting;
use crate::prelude::*;
use crate::state::{AppState, EventSourceConnection, RealtimeState};

pub(crate) fn disconnect_events(state: &AppState) {
    let Some(connection) = state.realtime.sse_connection.borrow_mut().take() else {
        return;
    };
    for (event_name, handler) in &connection.handlers {
        let _ = connection
            .source
            .remove_event_listener_with_callback(event_name, handler.as_ref().unchecked_ref());
    }
    connection.source.close();
}

pub(crate) fn connect_events(state: AppState) {
    // Replacing a connection must release its listeners before the new EventSource is created.
    disconnect_events(&state);
    let Ok(source) = EventSource::new("/api/events") else {
        return;
    };
    let mut handlers = Vec::with_capacity(3);
    // Event callbacks share application data but must not retain the connection that owns them.
    let callback_state = AppState {
        realtime: RealtimeState {
            sse_connection: Rc::new(RefCell::new(None)),
            ..state.realtime.clone()
        },
        ..state.clone()
    };

    let greeting_state = callback_state.clone();
    let greeting_handler =
        Closure::<dyn FnMut(web_sys::Event)>::new(move |event: web_sys::Event| {
            if let Ok(message) = event.dyn_into::<MessageEvent>() {
                if let Some(raw) = message.data().as_string() {
                    if let Ok(event) = serde_json::from_str::<RealtimeGreeting>(&raw) {
                        let is_admin = greeting_state
                            .user
                            .lock_ref()
                            .as_ref()
                            .is_some_and(|user| user.role.is_admin());
                        // The admin's public tree is the legacy campaign; named campaign
                        // greetings update only their own admin status lists.
                        if !is_admin || event.campaign_id == congratis_domain::LEGACY_CAMPAIGN_ID {
                            let greeting = Greeting {
                                ornament_number: event.ornament_number,
                                display_name: event.display_name,
                                surname: event.surname.unwrap_or_default(),
                                first_name: event.first_name.unwrap_or_default(),
                                avatar_url: event
                                    .avatar_filename
                                    .map(|filename| format!("/avatars/{filename}")),
                                message: event.message,
                                like_count: 0,
                                liked_by_me: false,
                            };
                            preload_avatar_images(std::slice::from_ref(&greeting));
                            let mut all = greeting_state.greetings.lock_mut();
                            if let Some(old) = all
                                .iter_mut()
                                .find(|g| g.ornament_number == greeting.ornament_number)
                            {
                                *old = greeting;
                            } else {
                                all.push(greeting);
                            }
                            all.sort_by_key(|item| item.ornament_number);
                            let submitted_count = all.len();
                            drop(all);
                            greeting_state.submitted_count.set(submitted_count);
                        }

                        if is_admin {
                            let state = greeting_state.clone();
                            spawn_local(async move {
                                refresh_admin_participants(state).await;
                            });
                        }
                    }
                }
            }
        });
    let _ = source
        .add_event_listener_with_callback("greeting", greeting_handler.as_ref().unchecked_ref());
    handlers.push(("greeting", greeting_handler));

    let resync_state = callback_state.clone();
    let resync_handler = Closure::<dyn FnMut(web_sys::Event)>::new(move |_: web_sys::Event| {
        let state = resync_state.clone();
        spawn_local(async move {
            load_greetings(state.clone()).await;
            load_campaign(state.clone()).await;
            if state
                .user
                .lock_ref()
                .as_ref()
                .is_some_and(|user| user.role.is_admin())
            {
                refresh_admin_participants(state).await;
            }
        });
    });
    let _ =
        source.add_event_listener_with_callback("resync", resync_handler.as_ref().unchecked_ref());
    handlers.push(("resync", resync_handler));

    // EventSource fires "open" both on the initial connection and after reconnects.
    // Reconcile against the API so a missed SSE notification cannot leave stale progress.
    let open_state = callback_state.clone();
    let open_handler = Closure::<dyn FnMut(web_sys::Event)>::new(move |_: web_sys::Event| {
        let state = open_state.clone();
        spawn_local(async move {
            load_greetings(state.clone()).await;
            load_campaign(state.clone()).await;
            if state
                .user
                .lock_ref()
                .as_ref()
                .is_some_and(|user| user.role.is_admin())
            {
                refresh_admin_participants(state).await;
            }
        });
    });
    let _ = source.add_event_listener_with_callback("open", open_handler.as_ref().unchecked_ref());
    handlers.push(("open", open_handler));

    *state.realtime.sse_connection.borrow_mut() = Some(EventSourceConnection { source, handlers });
}
