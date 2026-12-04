//! congratis-web: WASM-фронтенд (dominator).
//!
//! Слои: `models`/`state` → `api`/`data`/`session` → `realtime`/`presentation`/`dialog` → `views` → `app`.

mod api;
mod app;
mod avatars;
mod browser;
mod data;
mod dialog;
mod draft;
mod icons;
mod models;
mod prelude;
mod presentation;
mod realtime;
mod route;
mod session;
mod state;
mod styles;
mod util;
mod views;

use crate::app::{render, watch_routes};
use crate::dialog::install_dialog_keyboard_handler;
use crate::prelude::*;
use crate::realtime::presence::watch_presence_events;
use crate::route::Route;
use crate::session::restore_session;
use crate::state::AppState;
use crate::util::set_note;

#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn main() {
    console_error_panic_hook::set_once();
    styles::install();
    let state = AppState::new();
    install_dialog_keyboard_handler(state.clone());
    watch_presence_events(state.clone());

    // Capture the initial route before starting either asynchronous session flow.
    // An invitation exchange owns authentication for this page load; starting a
    // cookie restore in parallel can race with the exchange and render stale state.
    let initial_url = web_sys::window()
        .and_then(|window| window.location().href().ok())
        .unwrap_or_default();
    let initial_invitation = matches!(Route::from_url(&initial_url), Route::Invitation(_));

    watch_routes(state.clone());

    let app = render(state.clone());
    if let Some(root) = crate::browser::element_by_id::<web_sys::Element>("app") {
        append_dom(&root, app);
    }

    let current = state.clone();
    spawn_local(async move {
        if !initial_invitation && !current.exchanging.get() {
            if let Err(error) = restore_session(&current, false).await {
                if !current.exchanging.get() {
                    set_note(&current, format!("Не удалось проверить сессию: {error}"));
                }
            }
        }
        current.auth_ready.set_neq(true);
    });
}
