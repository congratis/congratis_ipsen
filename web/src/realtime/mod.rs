//! Владение realtime-подписками и состоянием браузерных соединений.

pub(crate) mod presence;
pub(crate) mod sse;

use crate::prelude::Mutable;

/// Realtime signals and the currently active presence socket.
#[derive(Clone)]
pub(crate) struct RealtimeState {
    pub(crate) sse_connection: std::rc::Rc<std::cell::RefCell<Option<sse::Subscription>>>,
    pub(crate) presence_socket: Mutable<Option<web_sys::WebSocket>>,
    /// Owns the reconnect loop for the current authenticated session only.
    pub(crate) presence_tasks: crate::util::TaskScope,
    /// Latest requested SSE reconciliation; newer events supersede older snapshots.
    pub(crate) reconcile_revision: Mutable<u32>,
    pub(crate) online_count: Mutable<usize>,
    pub(crate) presence_activity_at: Mutable<f64>,
}

impl RealtimeState {
    pub(crate) fn reset_for_session(&self) {
        self.presence_tasks.cancel_all();
        if let Some(socket) = self.presence_socket.get_cloned() {
            let _ = socket.close();
        }
        self.presence_socket.set(None);
        self.online_count.set(0);
        self.presence_activity_at.set(0.0);
    }

    pub(crate) fn new() -> Self {
        Self {
            sse_connection: std::rc::Rc::new(std::cell::RefCell::new(None)),
            presence_socket: Mutable::new(None),
            presence_tasks: crate::util::TaskScope::default(),
            reconcile_revision: Mutable::new(0),
            online_count: Mutable::new(0),
            presence_activity_at: Mutable::new(0.0),
        }
    }
}
