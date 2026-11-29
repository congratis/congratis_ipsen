//! Мелкие общие хелперы.

use crate::prelude::*;
use crate::state::AppState;

pub(crate) fn trace(msg: &str) {
    web_sys::console::log_1(&format!("[congratis] {msg}").into());
}

pub(crate) fn set_note(state: &AppState, value: impl Into<String>) {
    state.note.set(value.into());
}
