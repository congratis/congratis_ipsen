//! Мелкие общие хелперы.

use crate::api::ApiError;
use crate::prelude::*;
use crate::state::{AppState, Auth, EndReason};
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

const NOTICE_TTL_MS: i32 = 6_000;

/// Устанавливает сообщение и автоматически убирает его, если за это время
/// не появилось более новое уведомление.
fn set_timed_notice(notice: Mutable<String>, revision: Mutable<u32>, value: impl ToString) {
    let next_revision = revision.get().wrapping_add(1);
    revision.set(next_revision);
    notice.set(value.to_string());

    let callback = Closure::once_into_js(move || {
        if revision.get() == next_revision {
            notice.set(String::new());
        }
    });
    let _ = crate::browser::set_timeout(&callback, NOTICE_TTL_MS);
}

/// Глобальное уведомление для событий вне конкретной формы или операции.
pub(crate) fn set_note(state: &AppState, value: impl ToString) {
    set_timed_notice(state.note.clone(), state.note_revision.clone(), value);
}

/// Сообщение, принадлежащее только форме поздравления.
pub(crate) fn set_submission_note(state: &AppState, value: impl ToString) {
    set_timed_notice(
        state.submission.notice.clone(),
        state.submission_notice_revision.clone(),
        value,
    );
}

fn end_reason_for_error(error: &ApiError) -> Option<EndReason> {
    match error {
        ApiError::Unauthorized | ApiError::UnauthorizedMessage(_) => Some(EndReason::Expired),
        ApiError::SessionReplaced => Some(EndReason::Replaced),
        _ => None,
    }
}

/// Converts an authentication failure into a durable end state only for the
/// exact session that owned the request. A request started while anonymous must
/// never be allowed to expire a session installed while it was in flight.
pub(crate) fn mark_session_end_for_session(
    state: &AppState,
    request_session: Option<&Rc<crate::state::Session>>,
    error: &ApiError,
) {
    let Some(reason) = end_reason_for_error(error) else {
        return;
    };
    let Some(session) = request_session.filter(|session| state.is_authenticated_session(session))
    else {
        return;
    };
    match reason {
        EndReason::Expired => crate::realtime::presence::mark_session_expired(state, session),
        EndReason::Replaced => crate::realtime::presence::mark_session_ended(state, session),
    }
}

/// Compatibility helper for synchronous/current-session error paths.
pub(crate) fn mark_session_end_for_error(state: &AppState, error: &ApiError) {
    let session = state.current_session();
    mark_session_end_for_session(state, session.as_ref(), error);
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
        Err(error)
            if matches!(
                &error,
                ApiError::Unauthorized | ApiError::UnauthorizedMessage(_) | ApiError::SessionReplaced
            ) =>
        {
            mark_session_end_for_session(state, request_session, &error);
            None
        }
        Err(error) => {
            set_note(state, format!("{context}: {error}"));
            None
        }
    }
}

pub(crate) fn report<T>(
    state: &AppState,
    context: &str,
    result: Result<T, crate::api::ApiError>,
) -> Option<T> {
    result
        .map_err(|error| match (&error, state.auth.get_cloned()) {
            (
                ApiError::Unauthorized
                | ApiError::UnauthorizedMessage(_)
                | ApiError::SessionReplaced,
                _,
            ) => {
                mark_session_end_for_error(state, &error);
            }
            _ => set_note(state, format!("{context}: {error}")),
        })
        .ok()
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
    spawn_local(async move {
        let result = task(state.clone()).await;
        let auth_is_current = match (&auth_at_start, state.auth.get_cloned()) {
            (Auth::Authenticated(start), Auth::Authenticated(current)) => {
                Rc::ptr_eq(start, &current)
            }
            (Auth::Anonymous, Auth::Anonymous) | (Auth::Restoring, Auth::Restoring) => true,
            (
                Auth::Exchanging { ticket: start, .. },
                Auth::Exchanging {
                    ticket: current, ..
                },
            ) => start == &current,
            _ => false,
        };
        if !auth_is_current {
            return;
        }
        match result {
            Ok(Some(message)) => set_note(&state, message),
            Ok(None) => {}
            Err(error)
                if matches!(
                    &error,
                    ApiError::Unauthorized
                        | ApiError::UnauthorizedMessage(_)
                        | ApiError::SessionReplaced
                ) =>
            {
                // Auth failures are valid only for the exact current Authenticated Session.
                if session
                    .as_ref()
                    .is_some_and(|session| state.is_authenticated_session(session))
                {
                    mark_session_end_for_error(&state, &error);
                }
            }
            Err(error) => set_note(&state, error),
        }
    });
}

#[cfg(test)]
mod session_end_error_tests {
    use super::{end_reason_for_error, ApiError, EndReason};

    #[test]
    fn unauthorized_and_replaced_sessions_have_distinct_end_reasons() {
        assert_eq!(
            end_reason_for_error(&ApiError::Unauthorized),
            Some(EndReason::Expired)
        );
        assert_eq!(
            end_reason_for_error(&ApiError::SessionReplaced),
            Some(EndReason::Replaced)
        );
        assert_eq!(end_reason_for_error(&ApiError::Network), None);
    }
}
