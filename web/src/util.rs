//! Мелкие общие хелперы.

use crate::api::ApiError;
use crate::state::AppState;
use std::future::Future;
use wasm_bindgen_futures::spawn_local;

pub(crate) fn trace(msg: &str) {
    if cfg!(debug_assertions) {
        web_sys::console::log_1(&format!("[congratis] {msg}").into());
    }
}

pub(crate) fn set_note(state: &AppState, value: impl ToString) {
    state.note.set(value.to_string());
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
