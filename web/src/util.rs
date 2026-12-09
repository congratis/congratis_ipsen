//! Мелкие общие хелперы.

use crate::api::ApiError;
use crate::prelude::*;
use crate::state::{AppState, Auth};
use gloo_timers::future::TimeoutFuture;
use std::future::Future;
use wasm_bindgen_futures::spawn_local;

pub(crate) fn trace(msg: &str) {
    if cfg!(debug_assertions) {
        web_sys::console::log_1(&format!("[congratis] {msg}").into());
    }
}

/// RAII-дескриптор фоновой задачи: пока он жив, задача работает, при `drop` она отменяется
/// (текущий `await` просто не продолжится). Конкретный тип скрыт: он нужен только ради `Drop`.
pub(crate) type TaskHandle = Box<dyn std::any::Any>;

pub(crate) fn spawn_cancelable(task: impl Future<Output = ()> + 'static) -> TaskHandle {
    let (handle, task) = futures_signals::cancelable_future(task, || ());
    spawn_local(task);
    Box::new(handle)
}

/// How long a request the person is waiting on may stay silent before it counts as failed.
/// A dead connection that never errors would otherwise leave the control waiting forever.
pub(crate) const REQUEST_TIMEOUT_MS: u32 = 15_000;

/// The result of `first_of`: which of the two futures finished first.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Either<A, B> {
    Left(A),
    Right(B),
}

/// Resolves with whichever future finishes first and drops the other, so whatever the
/// loser owns is released with it. `a` is polled first, so it wins a tie.
pub(crate) async fn first_of<A: Future, B: Future>(a: A, b: B) -> Either<A::Output, B::Output> {
    let mut a = std::pin::pin!(a);
    let mut b = std::pin::pin!(b);
    std::future::poll_fn(move |cx| {
        if let std::task::Poll::Ready(value) = a.as_mut().poll(cx) {
            return std::task::Poll::Ready(Either::Left(value));
        }
        if let std::task::Poll::Ready(value) = b.as_mut().poll(cx) {
            return std::task::Poll::Ready(Either::Right(value));
        }
        std::task::Poll::Pending
    })
    .await
}

/// `work`, or `ApiError::Timeout` if `timer` fires first. The timer is a parameter so the
/// race is decided without a clock.
async fn within_timer<T>(
    work: impl Future<Output = Result<T, ApiError>>,
    timer: impl Future<Output = ()>,
) -> Result<T, ApiError> {
    match first_of(work, timer).await {
        Either::Left(result) => result,
        Either::Right(()) => Err(ApiError::Timeout),
    }
}

/// Bounds a request by `ms`. The abandoned request is dropped, not cancelled: the server
/// may still have handled it, which is why `Timeout` is an ambiguous error.
pub(crate) async fn within<T>(
    ms: u32,
    work: impl Future<Output = Result<T, ApiError>>,
) -> Result<T, ApiError> {
    within_timer(work, TimeoutFuture::new(ms)).await
}

/// Ведёт два будущих как одно. Результат готов, когда завершились оба; уже завершённое
/// не опрашивается повторно. Дроп результата дропает оба, поэтому всё, чем они владеют,
/// освобождается вместе с владельцем, а не отдельными задачами со своими дескрипторами.
pub(crate) async fn drive_both(a: impl Future<Output = ()>, b: impl Future<Output = ()>) {
    let mut a = std::pin::pin!(Some(a));
    let mut b = std::pin::pin!(Some(b));
    std::future::poll_fn(move |cx| {
        poll_unfinished(a.as_mut(), cx);
        poll_unfinished(b.as_mut(), cx);
        if a.is_none() && b.is_none() {
            std::task::Poll::Ready(())
        } else {
            std::task::Poll::Pending
        }
    })
    .await
}

fn poll_unfinished<F: Future<Output = ()>>(
    mut slot: std::pin::Pin<&mut Option<F>>,
    cx: &mut std::task::Context<'_>,
) {
    if let Some(future) = slot.as_mut().as_pin_mut() {
        if future.poll(cx).is_ready() {
            slot.set(None);
        }
    }
}

type TaskCompletion = std::rc::Rc<std::cell::Cell<bool>>;
type ScopedTask = (TaskCompletion, TaskHandle);
type ScopedTasks = std::rc::Rc<std::cell::RefCell<Vec<ScopedTask>>>;

/// Набор фоновых задач с общим владельцем. Отмена набора (или `drop` последней копии
/// вместе с задачами) отменяет все незавершённые задачи. Завершённые дескрипторы
/// очищаются лениво при следующем `spawn()` либо при `cancel_all()`/drop scope.
#[derive(Clone, Default)]
pub(crate) struct TaskScope {
    tasks: ScopedTasks,
}

impl TaskScope {
    pub(crate) fn spawn(&self, task: impl Future<Output = ()> + 'static) {
        let done = std::rc::Rc::new(std::cell::Cell::new(false));
        let finished = done.clone();
        let handle = spawn_cancelable(async move {
            task.await;
            finished.set(true);
        });
        let mut tasks = self.tasks.borrow_mut();
        // Ленивая очистка: завершённые дескрипторы удаляются при следующем spawn().
        // Если новых задач нет, они остаются до cancel_all() или уничтожения scope.
        tasks.retain(|(done, _)| !done.get());
        tasks.push((done, handle));
    }

    /// Отменяет все незавершённые задачи набора.
    pub(crate) fn cancel_all(&self) {
        // Дескрипторы дропаются уже после освобождения `RefCell`.
        let tasks = std::mem::take(&mut *self.tasks.borrow_mut());
        drop(tasks);
    }
}

const NOTICE_TTL_MS: u32 = 6_000;

/// Each notice owns one latest-value timer. A newer message cancels the previous
/// wait through map_future; no generation counter or detached JS callback is needed.
fn notice_expiry(notice: Mutable<String>) -> impl Future<Output = ()> + 'static {
    notice
        .signal_cloned()
        .map_future(|value| async move {
            if value.is_empty() {
                false
            } else {
                TimeoutFuture::new(NOTICE_TTL_MS).await;
                true
            }
        })
        .for_each(move |expired| {
            if expired == Some(true) {
                notice.set(String::new());
            }
            async {}
        })
}

/// Own notice timers for the application lifetime.
pub(crate) fn watch_timed_notices(state: &AppState) {
    state
        .app_tasks
        .clone()
        .spawn(notice_expiry(state.note.clone()));
    state
        .app_tasks
        .clone()
        .spawn(notice_expiry(state.submission.notice.clone()));
}

/// Глобальное уведомление для событий вне конкретной формы или операции.
pub(crate) fn set_note(state: &AppState, value: impl ToString) {
    state.note.set(value.to_string());
}

/// Сообщение, принадлежащее только форме поздравления.
pub(crate) fn set_submission_note(state: &AppState, value: impl ToString) {
    state.submission.notice.set(value.to_string());
}

/// Ends the session that owned a request when the server says it is gone. Only the
/// exact session still held by `Auth` may be ended: a request started while anonymous
/// must never end a session installed while it was in flight, and a second failure from
/// the same dead session finds `Auth` already anonymous and does nothing. The error
/// becomes the sign-in screen's note.
pub(crate) fn end_session_for_request(
    state: &AppState,
    request_session: Option<&Rc<crate::state::Session>>,
    error: &ApiError,
) {
    if !error.ends_session() {
        return;
    }
    if request_session.is_some_and(|session| state.holds_session(session)) {
        crate::session::end_session_to_login(state, error.clone());
    }
}

/// Synchronous/current-session variant of `end_session_for_request`.
pub(crate) fn end_current_session_for_error(state: &AppState, error: &ApiError) {
    let session = state.current_session();
    end_session_for_request(state, session.as_ref(), error);
}

/// Reports a request result against the session that initiated that request.
pub(crate) fn report_for_session<T>(
    state: &AppState,
    request_session: Option<&Rc<crate::state::Session>>,
    context: &str,
    result: Result<T, ApiError>,
) -> Option<T> {
    match result {
        Ok(value) => Some(value),
        Err(error) if error.ends_session() => {
            end_session_for_request(state, request_session, &error);
            None
        }
        Err(error) => {
            set_note(state, format!("{context}: {error}"));
            None
        }
    }
}

/// Запускает async-команду и централизованно отображает её результат.
pub(crate) fn run<Fut>(state: &AppState, task: impl FnOnce(AppState) -> Fut + 'static)
where
    Fut: Future<Output = Result<Option<String>, ApiError>> + 'static,
{
    let state = state.clone();
    let auth_at_start = state.auth.get_cloned();
    let session = match &auth_at_start {
        Auth::Authenticated(session) => Some(session.clone()),
        Auth::Restoring | Auth::Exchanging { .. } | Auth::Anonymous => None,
    };
    state.app_tasks.clone().spawn(async move {
        let result = task(state.clone()).await;
        let auth_is_current = auth_at_start.is_same_transition(&state.auth.get_cloned());
        if !auth_is_current {
            return;
        }
        match result {
            Ok(Some(message)) => set_note(&state, message),
            Ok(None) => {}
            // Auth failures are valid only for the exact current Authenticated Session.
            Err(error) if error.ends_session() => {
                end_session_for_request(&state, session.as_ref(), &error);
            }
            Err(error) => set_note(&state, error),
        }
    });
}

#[cfg(test)]
mod session_end_error_tests {
    use super::{end_session_for_request, ApiError};
    use crate::prelude::User;
    use crate::state::{AppState, Auth, Session};
    use congratis_api_types::auth::Role;
    use std::rc::Rc;

    fn session() -> Rc<Session> {
        Rc::new(Session::new(User {
            subject_id: "p".into(),
            role: Role::Participant,
            csrf_token: "csrf".into(),
        }))
    }

    #[test]
    fn only_auth_failures_end_a_session() {
        assert!(ApiError::Unauthorized.ends_session());
        assert!(ApiError::UnauthorizedMessage("x".into()).ends_session());
        assert!(ApiError::SessionReplaced.ends_session());
        for error in [
            ApiError::Network,
            ApiError::Forbidden,
            ApiError::Conflict,
            ApiError::Server,
            ApiError::Message("x".into()),
        ] {
            assert!(!error.ends_session(), "{error:?}");
        }
    }

    #[test]
    fn a_dead_session_goes_to_sign_in_with_the_reason_exactly_once() {
        let state = AppState::new();
        let held = session();
        state.auth.set(Auth::Authenticated(held.clone()));

        // Not an auth failure, or not the session `Auth` holds: nothing happens.
        end_session_for_request(&state, Some(&held), &ApiError::Network);
        end_session_for_request(&state, Some(&session()), &ApiError::Unauthorized);
        end_session_for_request(&state, None, &ApiError::Unauthorized);
        assert!(matches!(state.auth.get_cloned(), Auth::Authenticated(_)));
        assert!(state.note.get_cloned().is_empty());

        end_session_for_request(&state, Some(&held), &ApiError::SessionReplaced);
        assert!(matches!(state.auth.get_cloned(), Auth::Anonymous));
        assert_eq!(
            state.note.get_cloned(),
            ApiError::SessionReplaced.to_string()
        );

        // A late failure from the same dead session must not touch what follows it.
        state.note.set(String::new());
        end_session_for_request(&state, Some(&held), &ApiError::Unauthorized);
        assert!(state.note.get_cloned().is_empty());
    }
}

#[cfg(test)]
mod first_of_tests {
    use super::{first_of, within_timer, ApiError, Either};
    use std::future::{pending, ready, Future};
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    fn poll<F: Future>(future: F) -> Poll<F::Output> {
        pin!(future)
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
    }

    #[test]
    fn the_first_ready_future_wins_and_the_left_one_wins_a_tie() {
        assert_eq!(
            poll(first_of(ready(1), pending::<u8>())),
            Poll::Ready(Either::Left(1))
        );
        assert_eq!(
            poll(first_of(pending::<u8>(), ready(2))),
            Poll::Ready(Either::Right(2))
        );
        assert_eq!(
            poll(first_of(ready(1), ready(2))),
            Poll::Ready(Either::Left(1))
        );
        assert_eq!(
            poll(first_of(pending::<u8>(), pending::<u8>())),
            Poll::Pending
        );
    }

    #[test]
    fn a_silent_request_becomes_a_timeout_and_a_prompt_one_keeps_its_result() {
        let silent = pending::<Result<(), ApiError>>();
        assert_eq!(
            poll(within_timer(silent, ready(()))),
            Poll::Ready(Err(ApiError::Timeout))
        );
        assert_eq!(
            poll(within_timer(ready(Ok(7)), pending::<()>())),
            Poll::Ready(Ok(7))
        );
        assert_eq!(
            poll(within_timer(
                ready(Err::<(), _>(ApiError::Forbidden)),
                ready(())
            )),
            Poll::Ready(Err(ApiError::Forbidden))
        );
    }

    #[test]
    fn timeout_is_ambiguous_and_does_not_end_a_session() {
        assert!(ApiError::Timeout.is_ambiguous());
        assert!(!ApiError::Timeout.ends_session());
    }
}

#[cfg(test)]
mod drive_both_tests {
    use super::drive_both;
    use std::cell::Cell;
    use std::future::{poll_fn, Future};
    use std::pin::pin;
    use std::rc::Rc;
    use std::task::{Context, Poll, Waker};

    /// Ready after `polls` polls; panics if polled again after completing.
    fn after(polls: u32, finished: Rc<Cell<bool>>) -> impl Future<Output = ()> {
        let mut left = polls;
        poll_fn(move |_| {
            assert!(!finished.get(), "polled after completion");
            if left == 0 {
                finished.set(true);
                Poll::Ready(())
            } else {
                left -= 1;
                Poll::Pending
            }
        })
    }

    fn poll_once<F: Future<Output = ()>>(future: &mut std::pin::Pin<&mut F>) -> Poll<()> {
        future
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
    }

    #[test]
    fn it_is_ready_only_when_both_are_and_never_repolls_a_finished_one() {
        let (a, b) = (Rc::new(Cell::new(false)), Rc::new(Cell::new(false)));
        let mut both = pin!(drive_both(after(0, a.clone()), after(2, b.clone())));

        assert_eq!(poll_once(&mut both), Poll::Pending);
        assert!(a.get() && !b.get());
        assert_eq!(poll_once(&mut both), Poll::Pending);
        assert_eq!(poll_once(&mut both), Poll::Ready(()));
        assert!(a.get() && b.get());
    }

    #[test]
    fn dropping_it_drops_both_futures() {
        struct Flag(Rc<Cell<bool>>);
        impl Drop for Flag {
            fn drop(&mut self) {
                self.0.set(true);
            }
        }
        let (a, b) = (Rc::new(Cell::new(false)), Rc::new(Cell::new(false)));
        let (owned_a, owned_b) = (Flag(a.clone()), Flag(b.clone()));
        {
            let mut both = pin!(drive_both(
                async move {
                    let _owned = owned_a;
                    std::future::pending::<()>().await;
                },
                async move {
                    let _owned = owned_b;
                    std::future::pending::<()>().await;
                },
            ));
            assert_eq!(poll_once(&mut both), Poll::Pending);
            assert!(!a.get() && !b.get());
        }
        assert!(a.get() && b.get());
    }
}
