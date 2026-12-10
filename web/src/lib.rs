//! congratis-web: WASM-фронтенд (dominator).
//!
//! Слои: `models`/`state` → `api`/`data`/`session` → `realtime`/`presentation`/`dialog` → `views` → `app`.

mod api;
mod app;
mod auth_flow;
mod avatars;
mod browser;
mod data;
mod dialog;
mod draft;
mod icons;
mod ids;
mod like;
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
use crate::prelude::*;
use crate::realtime::presence::watch_presence_events;
use crate::realtime::tabs::start_tab_sync;
use crate::session::{start_auth_driver, start_session_driver};
use crate::state::AppState;

#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn main() {
    console_error_panic_hook::set_once();
    styles::install();

    let state = AppState::new();
    crate::like::watch_likes_used(&state);
    crate::views::submission_form::watch_submission_phase(&state);

    // Route observation only enforces authorization; the auth driver restores the cookie session.
    watch_routes(state.clone());
    start_auth_driver(state.clone());
    start_session_driver(state.clone());
    start_tab_sync(state.clone());
    watch_presence_events(state.clone());
    crate::util::watch_timed_notices(&state);

    let app = render(state.clone());
    if let Some(root) = crate::browser::element_by_id::<web_sys::Element>("app") {
        append_dom(&root, app);
    }
}
