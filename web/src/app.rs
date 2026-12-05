//! Корневой рендер и маршрутизация экранов.

use crate::prelude::*;
use crate::route::Route;
use crate::session::begin_invitation;
use crate::state::AppState;
use crate::views::admin::login::admin_login;
use crate::views::admin::screen::admin_screen;
use crate::views::landing::{landing_screen, loading_screen};
use crate::views::participant::participant_tree;

pub(crate) fn watch_routes(state: AppState) {
    // Process an invitation already present at startup before lib.rs starts restoring
    // a cookie session. The signal watcher below is asynchronous, so relying on its
    // first emission leaves a race in which restore_session can begin first.
    let initial_url = web_sys::window()
        .and_then(|window| window.location().href().ok())
        .unwrap_or_default();
    if let Route::Invitation(token) = Route::from_url(&initial_url) {
        begin_invitation(state.clone(), token);
    }

    let signal = map_ref! {
        let url = routing::url().signal_cloned(),
        let user = state.user.signal_cloned(),
        let ready = state.auth_ready.signal() => {
            (Route::from_url(url), user.clone(), *ready)
        }
    };

    state
        .app_tasks
        .clone()
        .spawn(signal.for_each(move |(route, user, ready)| {
            match (&route, &user) {
                (Route::Invitation(token), _) => begin_invitation(state.clone(), token.clone()),
                (Route::Admin, Some(user)) if ready && !user.role.is_admin() => {
                    routing::replace_url("/");
                }
                _ => {}
            }
            async {}
        }));
}

fn render_route(state: AppState, route: Route, user: Option<User>, ready: bool) -> Dom {
    if !ready {
        return loading_screen();
    }

    match user {
        Some(user) if user.role.is_admin() => match route {
            Route::Admin => admin_screen(state),
            Route::Landing | Route::Invitation(_) => participant_tree(state, user),
        },
        Some(user) => participant_tree(state, user),
        None => match route {
            Route::Admin => admin_login(state),
            Route::Landing | Route::Invitation(_) => landing_screen(state),
        },
    }
}

pub(crate) fn render(state: AppState) -> Dom {
    let render_state = state.clone();
    let view = map_ref! {
        let url = routing::url().signal_cloned(),
        let user = state.user.signal_cloned(),
        let ready = state.auth_ready.signal(),
        let exchanging = state.exchanging.signal() => {
            let show_ready = *ready && !*exchanging;
            Some(render_route(
                render_state.clone(),
                Route::from_url(url),
                user.clone(),
                show_ready,
            ))
        }
    };

    html!("div", {
        .child_signal(view)
    })
}
