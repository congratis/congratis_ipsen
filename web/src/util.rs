//! Мелкие общие хелперы.

use crate::api::ApiError;
use crate::prelude::*;
use crate::state::AppState;
use std::future::Future;
use wasm_bindgen_futures::spawn_local;

pub(crate) fn trace(msg: &str) {
    if cfg!(debug_assertions) {
        web_sys::console::log_1(&format!("[congratis] {msg}").into());
    }
}

const NOTICE_TTL_MS: i32 = 6_000;

/// Устанавливает сообщение и автоматически убирает его, если за это время
/// не появилось более новое уведомление.
fn set_timed_notice(
    notice: Mutable<String>,
    revision: Mutable<u32>,
    value: impl ToString,
) {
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

pub(crate) fn report<T>(
    state: &AppState,
    context: &str,
    result: Result<T, crate::api::ApiError>,
) -> Option<T> {
    result
        .map_err(|error| set_note(state, format!("{context}: {error}")))
        .ok()
}

/// Запускает async-команду и централизованно отображает её результат.
pub(crate) fn run<Fut>(state: &AppState, task: impl FnOnce(AppState) -> Fut + 'static)
where
    Fut: Future<Output = Result<Option<String>, ApiError>> + 'static,
{
    let state = state.clone();
    spawn_local(async move {
        match task(state.clone()).await {
            Ok(Some(message)) => set_note(&state, message),
            Ok(None) => {}
            Err(error) => set_note(&state, error),
        }
    });
}
