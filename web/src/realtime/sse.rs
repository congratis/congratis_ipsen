//! Реалтайм через Server-Sent Events.

use crate::data::{
    load_activity, load_campaign, load_greetings, refresh_selected, should_load_campaign_summary,
};
use crate::prelude::*;
use crate::state::{AppState, Session};
use gloo_timers::future::TimeoutFuture;
use wasm_bindgen::{JsCast, JsValue};

/// EventSource's own default reconnection delay. It paces our reopen of a stream
/// that the browser has given up on, so a persistent failure cannot spin.
const REOPEN_DELAY_MS: u32 = 3_000;

/// RAII-подписка: при освобождении снимает обработчики и закрывает EventSource.
pub(crate) struct Subscription {
    source: EventSource,
    handlers: Vec<gloo_events::EventListener>,
}

impl Subscription {
    fn new(url: &str) -> Result<Self, JsValue> {
        Ok(Self {
            source: EventSource::new(url)?,
            handlers: Vec::with_capacity(5),
        })
    }

    fn listen(
        &mut self,
        event_name: &'static str,
        callback: impl FnMut(&web_sys::Event) + 'static,
    ) {
        self.handlers.push(gloo_events::EventListener::new(
            self.source.unchecked_ref(),
            event_name,
            callback,
        ));
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        self.source.close();
    }
}

/// A stream needs a replacement only when the browser will not retry it by itself:
/// a `CLOSED` source (fatal HTTP status, or closed on purpose) or no source at all.
/// A `CONNECTING` source is already retrying on the browser's schedule, and
/// replacing it would discard that pacing.
fn needs_new_stream(ready_state: Option<u16>) -> bool {
    ready_state.is_none_or(|state| state == EventSource::CLOSED)
}

fn stream_needs_reopen(state: &AppState) -> bool {
    needs_new_stream(
        state
            .realtime
            .sse_connection
            .borrow()
            .as_ref()
            .map(|subscription| subscription.source.ready_state()),
    )
}

/// Событие только «поднимает ревизию»; саму сверку выполняет один конвейер (`reconciler`).
fn request_reconcile(revision: &Mutable<u32>) {
    revision.set(revision.get().wrapping_add(1));
}

/// Один долгоживущий конвейер на соединение: `map_future` отбрасывает незавершённую
/// сверку, когда приходит новая ревизия, поэтому устаревший ответ ничего не перезапишет.
/// Первая эмиссия (текущее значение) пропускается: начальную сверку делает событие `open`.
fn reconciler(state: AppState, is_admin: bool) -> impl std::future::Future<Output = ()> + 'static {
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
    pipeline
}

fn open_event_stream(state: AppState, session: Rc<Session>) {
    // Taking the previous subscription runs Drop before opening its replacement.
    state.realtime.sse_connection.borrow_mut().take();
    let Ok(mut subscription) = Subscription::new("/api/events") else {
        return;
    };

    let reconcile_revision = state.realtime.reconcile_revision.clone();
    let greeting_revision = reconcile_revision.clone();
    subscription.listen("greeting_submitted", move |_: &web_sys::Event| {
        request_reconcile(&greeting_revision);
    });

    let resync_revision = reconcile_revision.clone();
    subscription.listen("resync", move |_: &web_sys::Event| {
        request_reconcile(&resync_revision);
    });

    let phase_revision = reconcile_revision.clone();
    subscription.listen("phase_changed", move |_: &web_sys::Event| {
        request_reconcile(&phase_revision);
    });

    let revoked_state = state.clone();
    let revoked_session = session.clone();
    subscription.listen("session_revoked", move |_: &web_sys::Event| {
        // Stop this stream synchronously before its server-side close can emit
        // a second generic "error" probe. The session check below decides the
        // transition; a transient failure explicitly opens a fresh subscription.
        revoked_state.realtime.sse_connection.borrow_mut().take();
        let state = revoked_state.clone();
        let session = revoked_session.clone();
        state
            .app_tasks
            .clone()
            .spawn(crate::session::reconcile_revoked_session(state, session));
    });

    let error_state = state.clone();
    let error_session = session;
    let error_tasks = state.app_tasks.clone();
    subscription.listen("error", move |_: &web_sys::Event| {
        let state = error_state.clone();
        let session = error_session.clone();
        error_tasks
            .clone()
            .spawn(crate::session::reconcile_sse_connection(state, session));
    });

    subscription.listen("open", move |_: &web_sys::Event| {
        request_reconcile(&reconcile_revision);
    });

    *state.realtime.sse_connection.borrow_mut() = Some(subscription);
}

/// Initial session setup owns one data reconciler. Reconnects only replace
/// EventSource so a transient probe failure cannot accumulate duplicate pipelines.
pub(crate) fn connect_events(state: AppState, session: Rc<Session>) {
    let is_admin = session.user.role.is_admin();
    state
        .session_tasks
        .clone()
        .spawn(reconciler(state.clone(), is_admin));
    open_event_stream(state, session);
}

/// Reopen only the transport after an inconclusive /api/me probe.
pub(crate) fn reconnect_events(state: AppState, session: Rc<Session>) {
    open_event_stream(state, session);
}

/// After an inconclusive probe of a stream that raised `error`: leave a stream the
/// browser is still retrying alone; replace a closed one after a delay, and only
/// if the same session still owns the app and nobody has reopened it meanwhile.
pub(crate) async fn reopen_if_closed(state: AppState, session: Rc<Session>) {
    if !stream_needs_reopen(&state) {
        return;
    }
    TimeoutFuture::new(REOPEN_DELAY_MS).await;
    if state.is_authenticated_session(&session) && stream_needs_reopen(&state) {
        reconnect_events(state, session);
    }
}

#[cfg(test)]
mod tests {
    use super::{needs_new_stream, EventSource};

    #[test]
    fn a_connecting_or_open_stream_is_left_to_the_browser() {
        assert!(!needs_new_stream(Some(EventSource::CONNECTING)));
        assert!(!needs_new_stream(Some(EventSource::OPEN)));
    }

    #[test]
    fn a_closed_or_missing_stream_needs_a_replacement() {
        assert!(needs_new_stream(Some(EventSource::CLOSED)));
        assert!(needs_new_stream(None));
    }
}
