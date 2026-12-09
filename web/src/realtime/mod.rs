//! Владение realtime-подписками и состоянием браузерных соединений.

pub(crate) mod presence;
pub(crate) mod sse;
pub(crate) mod tabs;

use crate::prelude::{Mutable, SignalExt};
use crate::state::ResetTo;
use futures_signals::signal::Signal;

/// Запросы, поднятые монотонным счётчиком, как сигнал. Значение счётчика на момент
/// создания конвейера — снимок, а не событие, и даёт `None`; любая более поздняя
/// ревизия даёт `Some`. Состояние несёт сам сигнал, а не флаг внутри замыкания.
pub(crate) fn revisions_after_subscription(
    revision: &Mutable<u32>,
) -> impl Signal<Item = Option<u32>> + 'static {
    let baseline = revision.get();
    revision
        .signal()
        .filter_map(move |current| (current != baseline).then_some(current))
}

/// Поднимает ревизию: единственный способ «послать событие» через счётчик. Сигнал отдаёт
/// подписчику лишь последнее значение, поэтому несколько подъёмов до опроса сольются в
/// одно событие. Это безопасно, пока смысл события идемпотентен («сверься заново»); для
/// событий, которые нужно считать, счётчик не годится.
pub(crate) fn bump_revision(revision: &Mutable<u32>) {
    revision.set(revision.get().wrapping_add(1));
}

/// Realtime signals and the currently active presence socket. The SSE subscription is
/// not stored here: `sse::run` owns it for as long as its session task lives.
#[derive(Clone)]
pub(crate) struct RealtimeState {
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
        // Исчерпывающая деструктуризация: новое поле без решения о сбросе не скомпилируется.
        let Self {
            presence_socket,
            presence_tasks,
            // Монотонный токен: сброс позволил бы устаревшему событию выглядеть новым.
            reconcile_revision: _,
            online_count,
            presence_activity_at,
        } = self;
        let fresh = Self::new();
        presence_tasks.cancel_all();
        if let Some(socket) = presence_socket.get_cloned() {
            let _ = socket.close();
        }
        presence_socket.reset_to(&fresh.presence_socket);
        online_count.reset_to(&fresh.online_count);
        presence_activity_at.reset_to(&fresh.presence_activity_at);
    }

    pub(crate) fn new() -> Self {
        Self {
            presence_socket: Mutable::new(None),
            presence_tasks: crate::util::TaskScope::default(),
            reconcile_revision: Mutable::new(0),
            online_count: Mutable::new(0),
            presence_activity_at: Mutable::new(0.0),
        }
    }
}
