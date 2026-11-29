//! Черновики поздравлений в localStorage.

use crate::prelude::*;
use crate::state::AppState;

fn draft_storage_key(subject_id: &str) -> String {
    format!("congratis:draft:{subject_id}")
}
pub(crate) fn restore_draft(state: &AppState, subject_id: &str) {
    let Some(storage) = web_sys::window().and_then(|window| window.local_storage().ok().flatten())
    else {
        return;
    };
    let Ok(Some(raw)) = storage.get_item(&draft_storage_key(subject_id)) else {
        return;
    };
    let Ok(draft) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return;
    };
    if let Some(name) = draft.get("surname").and_then(serde_json::Value::as_str) {
        state.name.set(name.to_owned());
    }
    if let Some(name) = draft.get("first_name").and_then(serde_json::Value::as_str) {
        state.first_name.set(name.to_owned());
    }
    if let Some(message) = draft.get("message").and_then(serde_json::Value::as_str) {
        state.message.set(message.to_owned());
    }
}
pub(crate) fn persist_draft(state: &AppState, subject_id: &str) {
    let Some(storage) = web_sys::window().and_then(|window| window.local_storage().ok().flatten())
    else {
        return;
    };
    let draft = serde_json::json!({
        "surname": state.name.get_cloned(),
        "first_name": state.first_name.get_cloned(),
        "message": state.message.get_cloned()
    });
    if let Ok(raw) = serde_json::to_string(&draft) {
        let _ = storage.set_item(&draft_storage_key(subject_id), &raw);
    }
}
pub(crate) fn clear_draft(subject_id: &str) {
    if let Some(storage) =
        web_sys::window().and_then(|window| window.local_storage().ok().flatten())
    {
        let _ = storage.remove_item(&draft_storage_key(subject_id));
    }
}
