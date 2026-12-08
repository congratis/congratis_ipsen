//! Корневой рендер и маршрутизация экранов.

use crate::prelude::*;
use crate::route::Route;
use crate::state::{AppState, Auth};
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

fn screen_for(route: &Route, auth: &Auth) -> Screen {
    match (route, auth) {
        (Route::Invitation(_), Auth::Restoring) => Screen::Loading,
        (Route::Invitation(token), _) => Screen::Invitation(token.clone()),
        (Route::Landing, Auth::Restoring) | (Route::Admin, Auth::Restoring) => Screen::Loading,
        (
            Route::Landing,
            Auth::Exchanging {
                previous: Some(session),
                ..
            },
        ) if session.user.role.is_participant() => Screen::Participant(session.user.clone()),
        (Route::Landing, Auth::Exchanging { .. }) => Screen::Landing,
        (
            Route::Admin,
            Auth::Exchanging {
                previous: Some(session),
                ..
            },
        ) => {
            if session.user.role.is_admin() {
                Screen::Admin
            } else {
                Screen::Participant(session.user.clone())
            }
        }
        (Route::Admin, Auth::Exchanging { previous: None, .. }) => Screen::AdminLogin,
        (Route::Landing, Auth::Authenticated(session)) if session.user.role.is_participant() => {
            Screen::Participant(session.user.clone())
        }
        (Route::Landing, Auth::Authenticated(_)) | (Route::Landing, Auth::Anonymous) => {
            Screen::Landing
        }
        (Route::Admin, Auth::Authenticated(session)) if session.user.role.is_participant() => {
            Screen::Participant(session.user.clone())
        }
        (Route::Admin, Auth::Authenticated(_)) => Screen::Admin,
        (Route::Admin, Auth::Anonymous) => Screen::AdminLogin,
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
    fn restoring_auth_shows_loading() {
        assert_eq!(screen_for(&Route::Admin, &Auth::Restoring), Screen::Loading);
        assert_eq!(
            screen_for(&Route::Landing, &Auth::Restoring),
            Screen::Loading
        );
        assert_eq!(
            screen_for(&Route::Invitation("token".into()), &Auth::Restoring),
            Screen::Loading
        );
    }

    #[test]
    fn anonymous_users_get_the_route_entry_screen() {
        assert_eq!(
            screen_for(&Route::Admin, &Auth::Anonymous),
            Screen::AdminLogin
        );
        assert_eq!(
            screen_for(&Route::Landing, &Auth::Anonymous),
            Screen::Landing
        );
        assert_eq!(
            screen_for(&Route::Invitation("token".into()), &Auth::Anonymous),
            Screen::Invitation("token".into())
        );
    }

    #[test]
    fn authenticated_sessions_follow_route_and_role() {
        let admin = Auth::Authenticated(session(Role::Admin));
        let participant = Auth::Authenticated(session(Role::Participant));
        assert_eq!(screen_for(&Route::Admin, &admin), Screen::Admin);
        assert_eq!(screen_for(&Route::Landing, &admin), Screen::Landing);
        assert_eq!(
            screen_for(&Route::Admin, &participant),
            Screen::Participant(user(Role::Participant))
        );
        assert_eq!(
            screen_for(&Route::Landing, &participant),
            Screen::Participant(user(Role::Participant))
        );
    }

    #[test]
    fn invitation_route_takes_precedence_over_any_authenticated_role() {
        let route = Route::Invitation("token".into());
        for role in [Role::Admin, Role::Participant] {
            assert_eq!(
                screen_for(&route, &Auth::Authenticated(session(role))),
                Screen::Invitation("token".into())
            );
        }
    }

    #[test]
    fn invitation_screen_stays_mounted_during_exchange() {
        let route = Route::Invitation("token".into());
        for previous in [
            None,
            Some(session(Role::Participant)),
            Some(session(Role::Admin)),
        ] {
            let auth = Auth::Exchanging {
                ticket: Rc::new(()),
                previous,
                reconcile: false,
            };
            assert_eq!(
                screen_for(&route, &auth),
                Screen::Invitation("token".into())
            );
        }
    }

    #[test]
    fn landing_stays_mounted_during_exchange_without_a_previous_session() {
        let auth = Auth::Exchanging {
            ticket: Rc::new(()),
            previous: None,
            reconcile: false,
        };
        assert_eq!(screen_for(&Route::Landing, &auth), Screen::Landing);
    }

    #[test]
    fn exchanging_preserves_previous_participant_on_non_invitation_routes() {
        let auth = Auth::Exchanging {
            ticket: Rc::new(()),
            previous: Some(session(Role::Participant)),
            reconcile: false,
        };
        assert_eq!(
            screen_for(&Route::Landing, &auth),
            Screen::Participant(user(Role::Participant))
        );
        assert_eq!(
            screen_for(&Route::Admin, &auth),
            Screen::Participant(user(Role::Participant))
        );
    }

    #[test]
    fn admin_exchange_preserves_admin_workspace_on_admin_route() {
        let auth = Auth::Exchanging {
            ticket: Rc::new(()),
            previous: Some(session(Role::Admin)),
            reconcile: false,
        };
        assert_eq!(screen_for(&Route::Admin, &auth), Screen::Admin);
        assert_eq!(screen_for(&Route::Landing, &auth), Screen::Landing);
    }
}
