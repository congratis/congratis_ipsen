//! Реалтайм через Server-Sent Events.

use crate::api::{fetch_me, ApiError};
use crate::data::{
    load_activity, load_campaign, load_greetings, refresh_selected, should_load_campaign_summary,
};
use crate::prelude::*;
use crate::state::{AppState, Session};
use crate::util::{spawn_cancelable, TaskHandle};
use wasm_bindgen::JsValue;

/// Обработчик события, удерживаемый до закрытия EventSource.
type EventHandler = (&'static str, Closure<dyn FnMut(web_sys::Event)>);

/// RAII-подписка: при освобождении снимает обработчики и закрывает EventSource.
pub(crate) struct Subscription {
    source: EventSource,
    handlers: Vec<EventHandler>,
    /// Единственный конвейер сверки этого соединения; закрытие соединения отменяет его.
    reconciler: Option<TaskHandle>,
}

impl Subscription {
    fn new(url: &str) -> Result<Self, JsValue> {
        Ok(Self {
            source: EventSource::new(url)?,
            handlers: Vec::with_capacity(5),
            reconciler: None,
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

/// Событие только «поднимает ревизию»; саму сверку выполняет один конвейер (`spawn_reconciler`).
fn request_reconcile(revision: &Mutable<u32>) {
    revision.set(revision.get().wrapping_add(1));
}

/// Один долгоживущий конвейер на соединение: `map_future` отбрасывает незавершённую
/// сверку, когда приходит новая ревизия, поэтому устаревший ответ ничего не перезапишет.
/// Первая эмиссия (текущее значение) пропускается: начальную сверку делает событие `open`.
fn spawn_reconciler(state: AppState, is_admin: bool) -> TaskHandle {
    let mut first = true;
    let pipeline = state
        .realtime
        .reconcile_revision
        .signal()
        .map_future(move |_| {
            let skip = std::mem::replace(&mut first, false);
            let state = state.clone();
            async move {
                if skip {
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
        .for_each(|_| async {});
    spawn_cancelable(pipeline)
}

pub(crate) fn connect_events(state: AppState, session: Rc<Session>) {
    let is_admin = session.user.role.is_admin();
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

    // Event callbacks need only the revision signal, not the application aggregate.
    // The event intentionally carries no greeting text or author details.
    let reconcile_revision = state.realtime.reconcile_revision.clone();
    let greeting_revision = reconcile_revision.clone();
    subscription.listen("greeting_submitted", move |_: web_sys::Event| {
        request_reconcile(&greeting_revision);
    });

    let resync_revision = reconcile_revision.clone();
    subscription.listen("resync", move |_: web_sys::Event| {
        request_reconcile(&resync_revision);
    });

    // A committed phase transition changes the participant projection and available controls.
    let phase_revision = reconcile_revision.clone();
    subscription.listen("phase_changed", move |_: web_sys::Event| {
        request_reconcile(&phase_revision);
    });

    // A revoked session is not exposed by EventSource as a readable HTTP response.
    // Probe /api/me on connection errors so the previous device gets an explicit notice.
    let error_state = callback_state.clone();
    let error_session = session.clone();
    subscription.listen("error", move |_: web_sys::Event| {
        let state = error_state.clone();
        let session = error_session.clone();
        state.session_tasks.clone().spawn(async move {
            let result = fetch_me().await;
            // A stale connection may report after another session was installed.
            // Only mark the exact Session that owns this EventSource.
            if !state.is_authenticated_session(&session) {
                return;
            }
            match result {
                Ok(None) => crate::realtime::presence::mark_session_expired(&state, &session),
                Err(ApiError::SessionReplaced) => {
                    crate::realtime::presence::mark_session_ended(&state, &session);
                }
                Ok(Some(_)) | Err(_) => {}
            }
        });
    });

    // EventSource fires "open" both on initial connection and after reconnects.
    // Reconcile against the API so missed notifications cannot leave stale progress.
    subscription.reconciler = Some(spawn_reconciler(callback_state.clone(), is_admin));

    subscription.listen("open", move |_: web_sys::Event| {
        request_reconcile(&reconcile_revision);
    });

    *state.realtime.sse_connection.borrow_mut() = Some(subscription);
}
