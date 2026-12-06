//! Реалтайм через Server-Sent Events.

use crate::api::{fetch_me, ApiError};
use crate::data::{
    load_activity, load_campaign, load_greetings, refresh_selected, should_load_campaign_summary,
};
use crate::prelude::*;
use crate::state::{AppState, Auth, EndReason, Session};
use wasm_bindgen::{JsCast, JsValue};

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

pub(crate) fn connect_events(state: AppState, session: Rc<Session>) {
    let is_admin = session.user.role.is_admin();
    // Taking the previous subscription runs Drop before opening its replacement.
    state.realtime.sse_connection.borrow_mut().take();
    let Ok(mut subscription) = Subscription::new("/api/events") else {
        return;
    };

    // Event callbacks need only the revision signal, not the application aggregate.
    // The event intentionally carries no greeting text or author details.
    let reconcile_revision = state.realtime.reconcile_revision.clone();
    let greeting_revision = reconcile_revision.clone();
    subscription.listen("greeting_submitted", move |_: &web_sys::Event| {
        request_reconcile(&greeting_revision);
    });

    let resync_revision = reconcile_revision.clone();
    subscription.listen("resync", move |_: &web_sys::Event| {
        request_reconcile(&resync_revision);
    });

    // A committed phase transition changes the participant projection and available controls.
    let phase_revision = reconcile_revision.clone();
    subscription.listen("phase_changed", move |_: &web_sys::Event| {
        request_reconcile(&phase_revision);
    });

    // A revoked session is not exposed by EventSource as a readable HTTP response.
    // Probe /api/me on connection errors so the previous device gets an explicit notice.
    let auth = state.auth.clone();
    let session_tasks = state.session_tasks.clone();
    let presence_socket = state.realtime.presence_socket.clone();
    let presence_tasks = state.realtime.presence_tasks.clone();
    let error_session = session.clone();
    subscription.listen("error", move |_: &web_sys::Event| {
        let auth = auth.clone();
        let presence_socket = presence_socket.clone();
        let presence_tasks = presence_tasks.clone();
        let session = error_session.clone();
        session_tasks.clone().spawn(async move {
            let result = fetch_me().await;
            // A stale connection may report after another session was installed.
            // Capture only the handles needed to verify and end this exact Session.
            let is_current = matches!(
                auth.get_cloned(),
                Auth::Authenticated(current)
                    if Rc::ptr_eq(&current, &session) && current.ended.get().is_none()
            );
            if !is_current {
                return;
            }
            match result {
                Ok(None) => crate::realtime::presence::mark_session_ended_for_handles(
                    &auth,
                    &presence_socket,
                    &presence_tasks,
                    &session,
                    EndReason::Expired,
                ),
                Err(ApiError::SessionReplaced) => {
                    crate::realtime::presence::mark_session_ended_for_handles(
                        &auth,
                        &presence_socket,
                        &presence_tasks,
                        &session,
                        EndReason::Replaced,
                    );
                }
                Ok(Some(_)) | Err(_) => {}
            }
        });
    });

    // Reconciliation is session-owned, not connection-owned. It captures the full
    // data state but cannot form a cycle through the EventSource subscription.
    state
        .session_tasks
        .clone()
        .spawn(reconciler(state.clone(), is_admin));

    subscription.listen("open", move |_: &web_sys::Event| {
        request_reconcile(&reconcile_revision);
    });

    *state.realtime.sse_connection.borrow_mut() = Some(subscription);
}
