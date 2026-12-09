//! Реалтайм через Server-Sent Events.

use crate::api::{fetch_me, ApiError};
use crate::auth_flow::{decide_probe, tells_about_cookie, ProbeCause, ProbeTransition, Reopen};
use crate::data::{
    load_activity, load_campaign, load_greetings, refresh_selected, should_load_campaign_summary,
};
use crate::prelude::*;
use crate::session::apply_probe;
use crate::state::{AppState, CookieReads, Session};
use crate::util::drive_both;
use futures_signals::signal::Signal;
use gloo_timers::future::TimeoutFuture;
use std::pin::Pin;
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

/// Подписка одной сессии. Её владелец — будущее `run`: оно держит единственную сильную
/// ссылку (и зонд, который его же часть), а слушатели ссылаются на неё слабо, поэтому
/// дроп `run` освобождает `Subscription` и закрывает `EventSource`.
type Connection = Rc<RefCell<Option<Subscription>>>;

fn stream_needs_reopen(connection: &Connection) -> bool {
    needs_new_stream(
        connection
            .borrow()
            .as_ref()
            .map(|subscription| subscription.source.ready_state()),
    )
}

/// Событие только «поднимает ревизию»; саму сверку выполняет один конвейер (`reconciler`).
fn request_reconcile(revision: &Mutable<u32>) {
    super::bump_revision(revision);
}

/// Запросы на сверку как сигнал: см. `revisions_after_subscription`. Ревизия переживает
/// сессии (см. `RealtimeState::reset_for_session`), поэтому значение на момент создания
/// конвейера — снимок, а не событие.
fn reconcile_requests(revision: &Mutable<u32>) -> impl Signal<Item = Option<u32>> + 'static {
    super::revisions_after_subscription(revision)
}

async fn reconcile_snapshot(state: AppState, is_admin: bool) {
    load_greetings(state.clone()).await;
    load_activity(state.clone()).await;
    if should_load_campaign_summary(is_admin) {
        load_campaign(state).await;
    } else {
        refresh_selected(state).await;
    }
}

/// Один долгоживущий конвейер на соединение: `map_future` отбрасывает незавершённую
/// сверку, когда приходит новая ревизия, поэтому устаревший ответ ничего не перезапишет.
/// Начальную сверку делает событие `open`, а не снимок ревизии при создании конвейера.
fn reconciler(state: AppState, is_admin: bool) -> impl std::future::Future<Output = ()> + 'static {
    reconcile_requests(&state.realtime.reconcile_revision)
        .map_future(move |request| {
            let state = state.clone();
            async move {
                if request.is_some() {
                    reconcile_snapshot(state, is_admin).await;
                }
            }
        })
        .for_each(|_| async {})
}

/// События, которые только просят сверить данные. Их обработчик всегда один и тот же,
/// поэтому это таблица имён, а не по слушателю на каждое.
const RECONCILE_EVENTS: [&str; 4] = ["open", "greeting_submitted", "resync", "phase_changed"];

/// Слушатели ничего не решают и ничего не запускают: они лишь записывают причину
/// проверки сессии (`error`, `session_revoked`) или поднимают ревизию сверки данных.
/// Решает `auth_flow::decide_probe`, исполняет единственный конвейер `session_probe`.
fn open_event_stream(
    state: &AppState,
    connection: &Connection,
    causes: &Mutable<Option<ProbeCause>>,
) {
    // Taking the previous subscription runs Drop before opening its replacement.
    connection.borrow_mut().take();
    let Ok(mut subscription) = Subscription::new("/api/events") else {
        return;
    };

    for event_name in RECONCILE_EVENTS {
        let revision = state.realtime.reconcile_revision.clone();
        subscription.listen(event_name, move |_: &web_sys::Event| {
            request_reconcile(&revision);
        });
    }

    // Weak: the subscription owns this listener, so a strong reference would be a cycle.
    let owner = Rc::downgrade(connection);
    let revoked_causes = causes.clone();
    subscription.listen("session_revoked", move |_: &web_sys::Event| {
        // Stop this stream synchronously before its server-side close can emit
        // a second generic "error" probe; the cause is recorded only after that.
        if let Some(connection) = owner.upgrade() {
            connection.borrow_mut().take();
        }
        revoked_causes.set(Some(ProbeCause::Revoked));
    });

    let error_causes = causes.clone();
    subscription.listen("error", move |_: &web_sys::Event| {
        error_causes.set(Some(ProbeCause::TransportError));
    });

    *connection.borrow_mut() = Some(subscription);
}

/// Ответ зонда вместе с суждением о порядке чтений: `fresh` — ответ не обогнан более
/// поздним применённым чтением `/api/me`. Суждение выносит источник (`ordered_fetch`),
/// то есть граница с вводом-выводом, а не оператор сигнала.
struct Observed {
    result: Result<Option<User>, ApiError>,
    fresh: bool,
}

/// Источник зонда с нумерацией: номер берётся при отправке, ответ фиксируется при
/// получении. Это эффекты, и они здесь, на границе, а конвейер ниже их не касается.
fn ordered_fetch<F, Fut>(
    reads: CookieReads,
    fetch: F,
) -> impl Fn() -> Pin<Box<dyn Future<Output = Observed>>> + 'static
where
    F: Fn() -> Fut + 'static,
    Fut: Future<Output = Result<Option<User>, ApiError>> + 'static,
{
    move || {
        let ticket = reads.begin();
        let response = fetch();
        let reads = reads.clone();
        Box::pin(async move {
            let result = response.await;
            let fresh = reads.commit(ticket, tells_about_cookie(&result));
            Observed { result, fresh }
        })
    }
}

/// Причины проверки как сигнал решений. `map_future` вытесняет зонд, который ещё в
/// полёте, когда приходит новая причина: устаревший ответ `/api/me` не дойдёт до
/// решения, и «побеждает тот, кто закончил последним» невозможно. Состояние несёт
/// сам сигнал; зонд передаётся параметром, поэтому вытеснение проверяется без сети.
/// Сам конвейер чистый: только `decide_probe` и `settle_probe`.
fn probe_transitions<F, Fut>(
    causes: &Mutable<Option<ProbeCause>>,
    session: Rc<Session>,
    fetch: F,
) -> impl Signal<Item = Option<ProbeTransition>> + 'static
where
    F: Fn() -> Fut + 'static,
    Fut: Future<Output = Observed> + 'static,
{
    causes
        .signal()
        .map_future(move |cause| {
            let probe = cause.map(|cause| {
                let observed = fetch();
                let session = session.clone();
                async move {
                    let Observed { result, fresh } = observed.await;
                    settle_probe(decide_probe(cause, &session, result), cause, fresh)
                }
            });
            async move {
                match probe {
                    Some(probe) => Some(probe.await),
                    None => None,
                }
            }
        })
        .map(Option::flatten)
}

/// Ответ зонда, обогнанный более поздним чтением `/api/me`, ничего не говорит о том, кто
/// сейчас в cookie: решение о смене идентичности он не несёт, а обязанность возвращать
/// транспорт к жизни остаётся. Целевой отзыв (`Revoked`) — не о порядке чтений.
fn settle_probe(transition: ProbeTransition, cause: ProbeCause, fresh: bool) -> ProbeTransition {
    match transition {
        ProbeTransition::Reinstall(_) | ProbeTransition::End(_)
            if !fresh && matches!(cause, ProbeCause::TransportError) =>
        {
            ProbeTransition::Keep
        }
        other => other,
    }
}

/// Возвращает транспорт к жизни после зонда, который ничего не решил.
async fn recover_stream(
    state: &AppState,
    session: &Session,
    connection: &Connection,
    causes: &Mutable<Option<ProbeCause>>,
    reopen: Reopen,
) {
    match reopen {
        Reopen::Now => open_event_stream(state, connection, causes),
        Reopen::WhenClosed => {
            if !stream_needs_reopen(connection) {
                return;
            }
            TimeoutFuture::new(REOPEN_DELAY_MS).await;
            if state.holds_session(session) && stream_needs_reopen(connection) {
                open_event_stream(state, connection, causes);
            }
        }
    }
}

/// Конвейер зонда: причины → решения (`probe_transitions`) → эффекты (`apply_probe`).
/// Результат применяется, только пока `Auth` всё ещё держит эту сессию (например, не
/// идёт обмен приглашения).
fn session_probe(
    state: AppState,
    session: Rc<Session>,
    connection: Connection,
    causes: Mutable<Option<ProbeCause>>,
) -> impl Future<Output = ()> + 'static {
    probe_transitions(
        &causes,
        session.clone(),
        ordered_fetch(state.cookie_reads.clone(), fetch_me),
    )
    .for_each(move |transition| {
        let state = state.clone();
        let session = session.clone();
        let connection = connection.clone();
        let causes = causes.clone();
        async move {
            let Some(transition) = transition else {
                return;
            };
            if !state.holds_session(&session) {
                return;
            }
            if let Some(reopen) = apply_probe(&state, transition) {
                recover_stream(&state, &session, &connection, &causes, reopen).await;
            }
        }
    })
}

/// Всё реалтайм-хозяйство одной сессии как одно будущее: поток, сверка данных и зонд.
/// Будущее никогда не завершается само, его жизнь — это жизнь сессии. Отмена задачи
/// (`reset_session_state`) синхронно запрещает любой дальнейший код внутри и при
/// ближайшем пробуждении дропает будущее, а с ним и `EventSource`.
pub(crate) async fn run(state: AppState, session: Rc<Session>) {
    let is_admin = session.user.role.is_admin();
    let causes = Mutable::new(None);
    let connection = Connection::default();
    open_event_stream(&state, &connection, &causes);
    drive_both(
        reconciler(state.clone(), is_admin),
        session_probe(state, session, connection, causes),
    )
    .await;
}

#[cfg(test)]
mod tests {
    use super::{
        needs_new_stream, ordered_fetch, probe_transitions, reconcile_requests, request_reconcile,
        EventSource,
    };
    use crate::api::ApiError;
    use crate::auth_flow::{ProbeCause, ProbeTransition};
    use crate::prelude::User;
    use crate::state::{CookieReads, Session};
    use congratis_api_types::auth::Role;
    use futures_signals::signal::{Mutable, Signal};
    use std::cell::{Cell, RefCell};
    use std::collections::VecDeque;
    use std::future::{poll_fn, Future};
    use std::pin::{pin, Pin};
    use std::rc::Rc;
    use std::task::{Context, Poll, Waker};

    fn poll<S: Signal>(signal: Pin<&mut S>) -> Poll<Option<S::Item>> {
        signal.poll_change(&mut Context::from_waker(Waker::noop()))
    }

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

    #[test]
    fn the_revision_present_at_subscription_is_a_snapshot_not_an_event() {
        // The token outlives sessions, so a later session subscribes at a non-zero value.
        let revision = Mutable::new(41);
        let mut requests = pin!(reconcile_requests(&revision));

        assert_eq!(poll(requests.as_mut()), Poll::Ready(Some(None)));
        assert_eq!(poll(requests.as_mut()), Poll::Pending);
    }

    #[test]
    fn every_later_revision_is_a_request() {
        let revision = Mutable::new(41);
        let mut requests = pin!(reconcile_requests(&revision));
        assert_eq!(poll(requests.as_mut()), Poll::Ready(Some(None)));

        request_reconcile(&revision);
        assert_eq!(poll(requests.as_mut()), Poll::Ready(Some(Some(42))));
        request_reconcile(&revision);
        assert_eq!(poll(requests.as_mut()), Poll::Ready(Some(Some(43))));
    }

    #[test]
    fn a_request_raised_before_the_first_poll_is_not_swallowed() {
        let revision = Mutable::new(0);
        let mut requests = pin!(reconcile_requests(&revision));

        request_reconcile(&revision);
        assert_eq!(poll(requests.as_mut()), Poll::Ready(Some(Some(1))));
    }

    type Response = Result<Option<User>, ApiError>;
    type Slot = Rc<Cell<Option<Response>>>;

    fn user(subject_id: &str) -> User {
        User {
            subject_id: subject_id.into(),
            role: Role::Participant,
            csrf_token: format!("csrf-{subject_id}"),
        }
    }

    /// The session the tab under test holds.
    fn held(subject_id: &str) -> Rc<Session> {
        Rc::new(Session::new(user(subject_id)))
    }

    /// A probe whose response is delivered by hand, so a test decides who finishes when.
    fn slot() -> Slot {
        Rc::new(Cell::new(None))
    }

    fn pending_until(slot: Slot) -> impl Future<Output = Response> {
        poll_fn(move |_| match slot.take() {
            Some(response) => Poll::Ready(response),
            None => Poll::Pending,
        })
    }

    /// Each call of the injected probe takes the next prepared slot and counts itself.
    fn probes(
        slots: Vec<Slot>,
    ) -> (
        Rc<Cell<usize>>,
        impl Fn() -> Pin<Box<dyn Future<Output = Response>>>,
    ) {
        let calls = Rc::new(Cell::new(0));
        let counted = calls.clone();
        let queue = RefCell::new(VecDeque::from(slots));
        let probe = move || -> Pin<Box<dyn Future<Output = Response>>> {
            counted.set(counted.get() + 1);
            Box::pin(pending_until(
                queue.borrow_mut().pop_front().expect("unexpected probe"),
            ))
        };
        (calls, probe)
    }

    /// Polls until the signal has nothing more to say right now; returns the decisions.
    fn decisions<S: Signal<Item = Option<ProbeTransition>>>(
        mut signal: Pin<&mut S>,
    ) -> Vec<ProbeTransition> {
        let mut out = Vec::new();
        while let Poll::Ready(Some(item)) = poll(signal.as_mut()) {
            out.extend(item);
        }
        out
    }

    #[test]
    fn without_a_cause_no_probe_is_made() {
        let causes = Mutable::new(None);
        let (calls, probe) = probes(vec![]);
        let mut transitions = pin!(probe_transitions(
            &causes,
            held("same"),
            ordered_fetch(CookieReads::default(), probe)
        ));

        assert!(decisions(transitions.as_mut()).is_empty());
        assert_eq!(calls.get(), 0);
    }

    #[test]
    fn a_newer_cause_supersedes_the_probe_in_flight() {
        let causes = Mutable::new(None);
        let (first, second) = (slot(), slot());
        let (calls, probe) = probes(vec![first.clone(), second.clone()]);
        let mut transitions = pin!(probe_transitions(
            &causes,
            held("same"),
            ordered_fetch(CookieReads::default(), probe)
        ));

        causes.set(Some(ProbeCause::TransportError));
        assert!(decisions(transitions.as_mut()).is_empty());
        causes.set(Some(ProbeCause::Revoked));
        assert!(decisions(transitions.as_mut()).is_empty());
        assert_eq!(calls.get(), 2);

        // The abandoned probe answers last and would end the session; it must be ignored.
        second.set(Some(Ok(Some(user("replacement")))));
        first.set(Some(Ok(None)));
        let decided = decisions(transitions.as_mut());
        assert!(matches!(
            decided.as_slice(),
            [ProbeTransition::Reinstall(installed)] if *installed == user("replacement")
        ));
    }

    #[test]
    fn causes_raised_before_the_pipeline_runs_collapse_into_one_probe() {
        let causes = Mutable::new(None);
        let slot = slot();
        let (calls, probe) = probes(vec![slot.clone()]);
        let mut transitions = pin!(probe_transitions(
            &causes,
            held("same"),
            ordered_fetch(CookieReads::default(), probe)
        ));
        assert!(decisions(transitions.as_mut()).is_empty());

        causes.set(Some(ProbeCause::TransportError));
        causes.set(Some(ProbeCause::TransportError));
        causes.set(Some(ProbeCause::Revoked));
        assert!(decisions(transitions.as_mut()).is_empty());
        assert_eq!(calls.get(), 1);

        slot.set(Some(Ok(Some(user("same")))));
        assert!(matches!(
            decisions(transitions.as_mut()).as_slice(),
            [ProbeTransition::Reinstall(_)]
        ));
    }

    #[test]
    fn every_error_of_a_settled_probe_starts_a_fresh_one() {
        let causes = Mutable::new(None);
        let (first, second) = (slot(), slot());
        let (calls, probe) = probes(vec![first.clone(), second.clone()]);
        let mut transitions = pin!(probe_transitions(
            &causes,
            held("same"),
            ordered_fetch(CookieReads::default(), probe)
        ));

        causes.set(Some(ProbeCause::TransportError));
        assert!(decisions(transitions.as_mut()).is_empty());
        first.set(Some(Ok(Some(user("same")))));
        assert!(matches!(
            decisions(transitions.as_mut()).as_slice(),
            [ProbeTransition::Keep]
        ));

        causes.set(Some(ProbeCause::TransportError));
        assert!(decisions(transitions.as_mut()).is_empty());
        second.set(Some(Ok(None)));
        assert!(matches!(
            decisions(transitions.as_mut()).as_slice(),
            [ProbeTransition::End(_)]
        ));
        assert_eq!(calls.get(), 2);
    }

    #[test]
    fn a_dropped_stream_that_finds_another_identity_in_the_cookie_switches_to_it() {
        // Another tab signed in as someone else while this tab's stream was down.
        let causes = Mutable::new(None);
        let slot = slot();
        let (_, probe) = probes(vec![slot.clone()]);
        let mut transitions = pin!(probe_transitions(
            &causes,
            held("same"),
            ordered_fetch(CookieReads::default(), probe)
        ));

        causes.set(Some(ProbeCause::TransportError));
        assert!(decisions(transitions.as_mut()).is_empty());
        slot.set(Some(Ok(Some(user("someone-else")))));
        assert!(matches!(
            decisions(transitions.as_mut()).as_slice(),
            [ProbeTransition::Reinstall(installed)] if *installed == user("someone-else")
        ));
    }

    #[test]
    fn a_probe_answer_overtaken_by_a_newer_read_cannot_switch_the_identity() {
        let causes = Mutable::new(None);
        let reads = CookieReads::default();
        let slot = slot();
        let (_, probe) = probes(vec![slot.clone()]);
        let mut transitions = pin!(probe_transitions(
            &causes,
            held("same"),
            ordered_fetch(reads.clone(), probe)
        ));

        causes.set(Some(ProbeCause::TransportError));
        assert!(decisions(transitions.as_mut()).is_empty());
        // Another source's newer read of /api/me is applied while the probe is in flight.
        let newer = reads.begin();
        assert!(reads.commit(newer, true));
        slot.set(Some(Ok(Some(user("someone-else")))));
        // It says nothing about the cookie any more, but the stream is still looked after.
        assert!(matches!(
            decisions(transitions.as_mut()).as_slice(),
            [ProbeTransition::Keep]
        ));
    }
}
