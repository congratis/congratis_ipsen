//! Корневой рендер и маршрутизация экранов.

use crate::prelude::*;
use crate::route::Route;
use crate::state::{AppState, Auth, Session};
use crate::views::admin::login::admin_login;
use crate::views::admin::screen::admin_screen;
use crate::views::landing::{invitation_screen, landing_screen, loading_screen};
use crate::views::participant::participant_tree;

pub(crate) fn watch_routes(state: AppState) {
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
    Invitation(String),
}

fn screen_for_session(route: &Route, session: Option<&Session>) -> Screen {
    if let Route::Invitation(token) = route {
        return Screen::Invitation(token.clone());
    }
    match session {
        Some(session) if session.user.role.is_admin() => match route {
            Route::Admin => Screen::Admin,
            Route::Landing | Route::Invitation(_) => Screen::Landing,
        },
        Some(session) => Screen::Participant(session.user.clone()),
        None => match route {
            Route::Admin => Screen::AdminLogin,
            Route::Landing => Screen::Landing,
            Route::Invitation(token) => Screen::Invitation(token.clone()),
        },
    }
}

fn screen_for(route: &Route, auth: &Auth) -> Screen {
    match auth {
        Auth::Restoring => Screen::Loading,
        Auth::Exchanging { previous, .. } => match previous {
            Some(session) if session.user.role.is_participant() => {
                Screen::Participant(session.user.clone())
            }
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
        Screen::Invitation(token) => invitation_screen(state, token),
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
        for route in [Route::Landing, Route::Admin] {
            assert_eq!(
                screen_for(&route, &auth),
                Screen::Participant(user(Role::Participant))
            );
        }
    }

    #[test]
    fn invitation_route_requires_confirmation_even_with_an_existing_session() {
        let auth = Auth::Authenticated(session(Role::Participant));
        assert_eq!(
            screen_for(&Route::Invitation("token".to_owned()), &auth),
            Screen::Invitation("token".to_owned())
        );
    }

    #[test]
    fn exchanging_preserves_the_previous_authenticated_screen() {
        let previous = session(Role::Participant);
        let auth = Auth::Exchanging {
            ticket: std::rc::Rc::new(()),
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
            ticket: std::rc::Rc::new(()),
            previous: None,
            reconcile: false,
        };
        assert_eq!(
            screen_for(&Route::Invitation("token".to_owned()), &auth),
            Screen::Loading
        );
    }

    #[test]
    fn invitation_route_shows_confirmation_without_authenticating() {
        assert_eq!(
            screen_for(&Route::Invitation("another".to_owned()), &Auth::Anonymous),
            Screen::Invitation("another".to_owned())
        );
        assert_eq!(
            screen_for(&Route::Landing, &Auth::Anonymous),
            Screen::Landing
        );
    }
}
