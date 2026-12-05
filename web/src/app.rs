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
    }
    // Повторная эмиссия с теми же route/user/ready не должна повторно запускать побочный эффект.
    .dedupe_cloned();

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

/// Какой экран показывать. Сравнивается через `PartialEq`, поэтому `render` пересобирает
/// дерево только при реальной смене экрана, а не при каждой эмиссии `url`/`user`/`ready`.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Screen {
    Loading,
    AdminLogin,
    Admin,
    Participant(User),
    Landing,
}

fn screen_for(route: &Route, user: Option<&User>, ready: bool) -> Screen {
    if !ready {
        return Screen::Loading;
    }
    match user {
        Some(user) if user.role.is_admin() => match route {
            Route::Admin => Screen::Admin,
            Route::Landing | Route::Invitation(_) => Screen::Participant(user.clone()),
        },
        Some(user) => Screen::Participant(user.clone()),
        None => match route {
            Route::Admin => Screen::AdminLogin,
            Route::Landing | Route::Invitation(_) => Screen::Landing,
        },
    }
}

fn render_screen(state: AppState, screen: Screen) -> Dom {
    match screen {
        Screen::Loading => loading_screen(),
        Screen::AdminLogin => admin_login(state),
        Screen::Admin => admin_screen(state),
        Screen::Participant(user) => participant_tree(state, user),
        Screen::Landing => landing_screen(state),
    }
}

pub(crate) fn render(state: AppState) -> Dom {
    let render_state = state.clone();
    let screen = map_ref! {
        let url = routing::url().signal_cloned(),
        let user = state.user.signal_cloned(),
        let ready = state.auth_ready.signal(),
        let exchanging = state.exchanging.signal() => {
            screen_for(&Route::from_url(url), user.as_ref(), *ready && !*exchanging)
        }
    }
    .dedupe_cloned();

    html!("div", {
        .event(clone!(state => move |event: crate::dialog::AppKeyDown| {
            crate::dialog::handle_dialog_keyboard(&state, event);
        }))
        .child_signal(screen.map(move |screen| Some(render_screen(render_state.clone(), screen))))
    })
}

#[cfg(test)]
mod tests {
    use super::{screen_for, Screen};
    use crate::route::Route;
    use congratis_api_types::auth::{Role, User};

    fn user(role: Role) -> User {
        User {
            subject_id: "subject".to_owned(),
            role,
            csrf_token: "csrf".to_owned(),
        }
    }

    #[test]
    fn nothing_but_loading_is_shown_until_auth_is_ready() {
        let admin = user(Role::Admin);
        assert_eq!(
            screen_for(&Route::Admin, Some(&admin), false),
            Screen::Loading
        );
        assert_eq!(screen_for(&Route::Landing, None, false), Screen::Loading);
    }

    #[test]
    fn guests_get_login_on_admin_route_and_landing_elsewhere() {
        assert_eq!(screen_for(&Route::Admin, None, true), Screen::AdminLogin);
        assert_eq!(screen_for(&Route::Landing, None, true), Screen::Landing);
        assert_eq!(
            screen_for(&Route::Invitation("token".to_owned()), None, true),
            Screen::Landing
        );
    }

    #[test]
    fn admin_sees_workspace_only_on_admin_route() {
        let admin = user(Role::Admin);
        assert_eq!(screen_for(&Route::Admin, Some(&admin), true), Screen::Admin);
        assert_eq!(
            screen_for(&Route::Landing, Some(&admin), true),
            Screen::Participant(admin)
        );
    }

    #[test]
    fn participants_always_get_their_tree() {
        let participant = user(Role::Participant);
        for route in [
            Route::Landing,
            Route::Admin,
            Route::Invitation("token".to_owned()),
        ] {
            assert_eq!(
                screen_for(&route, Some(&participant), true),
                Screen::Participant(participant.clone())
            );
        }
    }

    #[test]
    fn route_changes_that_keep_the_screen_compare_equal() {
        // Именно на этом равенстве держится dedupe: смена URL внутри лендинга
        // не должна пересобирать приложение.
        assert_eq!(
            screen_for(&Route::Landing, None, true),
            screen_for(&Route::Invitation("another".to_owned()), None, true)
        );
    }
}
