//! Корневой рендер и маршрутизация экранов.

use crate::prelude::*;
use crate::route::Route;
use crate::session::begin_invitation;
use crate::state::{AppState, Auth, Session};
use crate::views::admin::login::admin_login;
use crate::views::admin::screen::admin_screen;
use crate::views::landing::{landing_screen, loading_screen};
use crate::views::participant::participant_tree;

pub(crate) fn watch_routes(state: AppState) {
    // Start an invitation synchronously before the auth driver subscribes to Auth.
    let initial_url = web_sys::window()
        .and_then(|window| window.location().href().ok())
        .unwrap_or_default();
    if let Route::Invitation(token) = Route::from_url(&initial_url) {
        begin_invitation(state.clone(), token);
    }

    // Invitation side effects depend only on URL changes. Auth emissions must not
    // replay a second invitation after a non-interruptible exchange completes.
    let invitations = routing::url()
        .signal_cloned()
        .map(|url| Route::from_url(&url))
        .dedupe_cloned();
    state.app_tasks.clone().spawn(invitations.for_each({
        let state = state.clone();
        move |route| {
            if let Route::Invitation(token) = route {
                begin_invitation(state.clone(), token);
            }
            async {}
        }
    }));

    // Route authorization is a separate observer; it never starts a POST.
    let guard = map_ref! {
        let url = routing::url().signal_cloned(),
        let auth = state.auth.signal_cloned() => {
            (Route::from_url(url), auth.user())
        }
    }
    .dedupe_cloned();

    state
        .app_tasks
        .clone()
        .spawn(guard.for_each(move |(route, user)| {
            if let (Route::Admin, Some(user)) = (&route, &user) {
                if !user.role.is_admin() {
                    routing::replace_url("/");
                }
            }
            async {}
        }));
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Screen {
    Loading,
    AdminLogin,
    Admin,
    Participant(User),
    Landing,
}

fn screen_for_session(route: &Route, session: Option<&Session>) -> Screen {
    match session {
        Some(session) if session.user.role.is_admin() => match route {
            Route::Admin => Screen::Admin,
            Route::Landing | Route::Invitation(_) => Screen::Landing,
        },
        Some(session) => Screen::Participant(session.user.clone()),
        None => match route {
            Route::Admin => Screen::AdminLogin,
            Route::Landing | Route::Invitation(_) => Screen::Landing,
        },
    }
}

fn screen_for(route: &Route, auth: &Auth) -> Screen {
    match auth {
        Auth::Restoring => Screen::Loading,
        Auth::Exchanging { previous, .. } => match previous {
            Some(session) => screen_for_session(route, Some(session)),
            None => Screen::Loading,
        },
        Auth::Anonymous => screen_for_session(route, None),
        Auth::Authenticated(session) => screen_for_session(route, Some(session)),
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
        let auth = state.auth.signal_cloned() => {
            screen_for(&Route::from_url(url), auth)
        }
    }
    .dedupe_cloned();

    html!("div", {
        .future(crate::util::timed_notice(state.note.clone()))
        .future(crate::util::timed_notice(state.submission.notice.clone()))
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
    use crate::state::{Auth, Session};
    use congratis_api_types::auth::{Role, User};
    use std::rc::Rc;

    fn user(role: Role) -> User {
        User {
            subject_id: "subject".to_owned(),
            role,
            csrf_token: "csrf".to_owned(),
        }
    }

    fn session(role: Role) -> Rc<Session> {
        Rc::new(Session::new(user(role)))
    }

    #[test]
    fn restoring_auth_shows_only_loading() {
        assert_eq!(screen_for(&Route::Admin, &Auth::Restoring), Screen::Loading);
    }

    #[test]
    fn anonymous_users_get_login_or_landing_by_route() {
        assert_eq!(
            screen_for(&Route::Admin, &Auth::Anonymous),
            Screen::AdminLogin
        );
        assert_eq!(
            screen_for(&Route::Landing, &Auth::Anonymous),
            Screen::Landing
        );
    }

    #[test]
    fn admin_sees_workspace_only_on_admin_route() {
        let auth = Auth::Authenticated(session(Role::Admin));
        assert_eq!(screen_for(&Route::Admin, &auth), Screen::Admin);
        assert_eq!(screen_for(&Route::Landing, &auth), Screen::Landing);
    }

    #[test]
    fn participants_always_get_their_tree() {
        let auth = Auth::Authenticated(session(Role::Participant));
        for route in [
            Route::Landing,
            Route::Admin,
            Route::Invitation("token".to_owned()),
        ] {
            assert_eq!(
                screen_for(&route, &auth),
                Screen::Participant(user(Role::Participant))
            );
        }
    }

    #[test]
    fn exchanging_preserves_the_previous_authenticated_screen() {
        let previous = session(Role::Participant);
        let auth = Auth::Exchanging {
            ticket: 1,
            previous: Some(previous),
            reconcile: false,
        };
        assert_eq!(
            screen_for(&Route::Invitation("token".to_owned()), &auth),
            Screen::Participant(user(Role::Participant))
        );
    }

    #[test]
    fn exchanging_without_a_previous_session_shows_loading() {
        let auth = Auth::Exchanging {
            ticket: 1,
            previous: None,
            reconcile: false,
        };
        assert_eq!(
            screen_for(&Route::Invitation("token".to_owned()), &auth),
            Screen::Loading
        );
    }

    #[test]
    fn route_changes_that_keep_the_screen_compare_equal() {
        assert_eq!(
            screen_for(&Route::Landing, &Auth::Anonymous),
            screen_for(&Route::Invitation("another".to_owned()), &Auth::Anonymous)
        );
    }
}
