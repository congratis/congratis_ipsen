//! Корневой рендер и маршрутизация экранов.

use crate::prelude::*;
use crate::route::Route;
use crate::state::{AppState, Auth};
use crate::views::admin::login::admin_login;
use crate::views::admin::screen::admin_screen;
use crate::views::landing::{invitation_screen, landing_screen, loading_screen};
use crate::views::participant::participant_tree;

pub(crate) fn watch_routes(state: AppState) {
    watch_authenticated_session(state.clone());
    watch_invitation_timeout(state.clone());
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

/// Clear app-owned invitation input as a reaction to a newly installed session.
fn watch_authenticated_session(state: AppState) {
    let invitation_input = state.invitation_input.clone();
    let observer = state
        .auth
        .signal_cloned()
        .map(|auth| match auth {
            Auth::Authenticated(session) => Some(session.id),
            Auth::Restoring | Auth::Exchanging { .. } | Auth::Anonymous => None,
        })
        .dedupe()
        .for_each(move |session| {
            if session.is_some() {
                invitation_input.set(String::new());
            }
            async {}
        });
    state.app_tasks.clone().spawn(observer);
}

/// Return to the landing page after an invitation confirmation has been idle.
fn watch_invitation_timeout(state: AppState) {
    const INVITATION_TIMEOUT_MS: u32 = 15_000;

    let invitation = map_ref! {
        let url = routing::url().signal_cloned(),
        let auth = state.auth.signal_cloned() => {
            match Route::from_url(url) {
                Route::Invitation(token)
                    if matches!(auth, Auth::Anonymous | Auth::Authenticated(_)) =>
                {
                    Some(token)
                }
                Route::Landing | Route::Admin | Route::Invitation(_) => None,
            }
        }
    }
    .dedupe_cloned();

    let timeout = invitation
        .map_future(|token| async move {
            if let Some(token) = token {
                gloo_timers::future::TimeoutFuture::new(INVITATION_TIMEOUT_MS).await;
                Some(token)
            } else {
                None
            }
        })
        .for_each(|expired| {
            if expired.is_some() {
                routing::go_to_url("/");
            }
            async {}
        });

    state.app_tasks.clone().spawn(timeout);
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
    if matches!(auth, Auth::Restoring) {
        return Screen::Loading;
    }

    match (route, auth.visible_user()) {
        (Route::Invitation(token), _) => Screen::Invitation(token.clone()),
        (_, Some(user)) if user.role.is_participant() => Screen::Participant(user.clone()),
        (Route::Admin, Some(_)) => Screen::Admin,
        (Route::Admin, None) => Screen::AdminLogin,
        (Route::Landing, _) => Screen::Landing,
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
