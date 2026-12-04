//! Владение realtime-подписками и состоянием браузерных соединений.

pub(crate) mod presence;
pub(crate) mod sse;

use crate::prelude::Mutable;
use gloo_timers::callback::Timeout;
use std::cell::RefCell;
use std::rc::Rc;

/// Состояние соединений и ограничителей активности, изолированное от доменного AppState.
#[derive(Clone)]
pub(crate) struct RealtimeState {
    pub(crate) sse_connection: Rc<RefCell<Option<sse::Subscription>>>,
    pub(crate) presence_connection: Rc<RefCell<Option<presence::PresenceConnection>>>,
    pub(crate) presence_reconnect_timeout: Rc<RefCell<Option<Timeout>>>,
    pub(crate) presence_retry_delay_ms: Rc<RefCell<u32>>,
    /// Latest requested SSE reconciliation; newer events supersede older snapshots.
    pub(crate) reconcile_revision: Mutable<u32>,
    pub(crate) online_count: Mutable<usize>,
    pub(crate) presence_activity_at: Rc<RefCell<f64>>,
}

impl RealtimeState {
    pub(crate) fn reset_for_session(&self) {
        self.online_count.set(0);
        *self.presence_activity_at.borrow_mut() = 0.0;
    }

    pub(crate) fn new() -> Self {
        Self {
            sse_connection: Rc::new(RefCell::new(None)),
            presence_connection: Rc::new(RefCell::new(None)),
            presence_reconnect_timeout: Rc::new(RefCell::new(None)),
            presence_retry_delay_ms: Rc::new(RefCell::new(2_500)),
            reconcile_revision: Mutable::new(0),
            online_count: Mutable::new(0),
            presence_activity_at: Rc::new(RefCell::new(0.0)),
        }
    }
}
