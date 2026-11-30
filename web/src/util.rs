//! Мелкие общие хелперы.

use crate::state::AppState;

pub(crate) fn trace(msg: &str) {
    web_sys::console::log_1(&format!("[congratis] {msg}").into());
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
