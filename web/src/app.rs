//! Корневой рендер и маршрутизация экранов.

use crate::prelude::*;
use crate::route::{Route, INVITATION_TIMEOUT_MS};
use crate::state::{AppState, Auth};
use crate::views::admin::login::admin_login;
use crate::views::admin::screen::admin_screen;
use crate::views::landing::{invitation_screen, landing_screen, loading_screen};
use crate::views::participant::participant_tree;

pub(crate) fn watch_routes(state: AppState) {
    watch_session_installed(state.clone());
    watch_invitation_timeout(state.clone());
    // Route authorization is a separate observer; it never starts a POST.
    // `Route::Admin` для не-админа: что показывать решает `screen_for` (главный),
    // этот guard лишь нормализует URL под уже выбранный экран.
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

/// Единственное правило «приглашение принято»: очистить поле и уйти с маршрута
/// приглашения. Ключ наблюдателя: `SessionId` из `Auth::session()` (он сохраняется на
/// время `Exchanging`, поэтому неудачный обмен ключ не меняет) и `invitation_confirmed`
/// (подтверждение той же сессии через cookie, где `SessionId` не меняется).
/// URL читается из `routing::url()`, источника истины для роутера.
fn watch_session_installed(state: AppState) {
    let invitation_input = state.invitation_input.clone();
    let accepted = map_ref! {
        let id = state.auth.signal_cloned().map(|auth| auth.session().map(|session| session.id)),
        let confirmed = state.invitation_confirmed.signal() => {
            (*id, *confirmed)
        }
    }
    .dedupe();
    let observer = accepted.for_each(move |(id, _)| {
        if id.is_some() {
            invitation_input.set(String::new());
            if matches!(
                Route::from_url(&routing::url().get_cloned()),
                Route::Invitation(_)
            ) {
                routing::replace_url("/");
            }
        }
        async {}
    });
    state.app_tasks.clone().spawn(observer);
}

/// Выход с экрана приглашения (кнопка «Отмена» и таймер). `replace`, а не `push`:
/// иначе Back вернёт на экран приглашения и запустит таймер заново.
pub(crate) fn leave_invitation() {
    routing::replace_url("/");
}

/// Токен приглашения, ожидающего подтверждения. Пока идёт обмен или восстановление
/// сессии, а также вне маршрута приглашения, ждать нечего: `None`.
fn pending_invitation(route: &Route, auth: &Auth) -> Option<String> {
    match (route, auth) {
        (Route::Invitation(token), Auth::Anonymous | Auth::Authenticated(_)) => Some(token.clone()),
        (Route::Invitation(_), Auth::Restoring | Auth::Exchanging { .. })
        | (Route::Landing | Route::Admin, _) => None,
    }
}

/// Return to the landing page after an invitation confirmation has been idle.
fn watch_invitation_timeout(state: AppState) {
    let pending = map_ref! {
        let url = routing::url().signal_cloned(),
        let auth = state.auth.signal_cloned() => {
            pending_invitation(&Route::from_url(url), auth)
        }
    }
    .dedupe_cloned();

    // `map_future` отдаёт `Option<Output>`: `None`, пока future не завершён. Поэтому
    // истечение определяется по `Some(true)`, как в `util::notice_expiry`.
    let expiry = pending
        .map_future(|token| async move {
            if token.is_none() {
                return false;
            }
            gloo_timers::future::TimeoutFuture::new(INVITATION_TIMEOUT_MS).await;
            true
        })
        .for_each(|expired| {
            if expired == Some(true) {
                leave_invitation();
            }
            async {}
        });

    state.app_tasks.clone().spawn(expiry);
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

/// Главное место, где роль решает судьбу `Route::Admin`: участник всегда получает своё
/// дерево, даже на `/#/admin`. Guard в `watch_routes` только приводит URL в соответствие.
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
    use super::{pending_invitation, screen_for, Screen};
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
                reconcile_revision: 0,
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
            reconcile_revision: 0,
        };
        assert_eq!(screen_for(&Route::Landing, &auth), Screen::Landing);
    }

    #[test]
    fn exchanging_preserves_previous_participant_on_non_invitation_routes() {
        let auth = Auth::Exchanging {
            ticket: Rc::new(()),
            previous: Some(session(Role::Participant)),
            reconcile: false,
            reconcile_revision: 0,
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
            reconcile_revision: 0,
        };
        assert_eq!(screen_for(&Route::Admin, &auth), Screen::Admin);
        assert_eq!(screen_for(&Route::Landing, &auth), Screen::Landing);
    }

    #[test]
    fn invitation_timer_runs_only_on_an_idle_invitation_screen() {
        let invitation = Route::Invitation("token".into());
        let exchanging = Auth::Exchanging {
            ticket: Rc::new(()),
            previous: None,
            reconcile: false,
            reconcile_revision: 0,
        };
        for auth in [
            Auth::Anonymous,
            Auth::Authenticated(session(Role::Participant)),
        ] {
            assert_eq!(pending_invitation(&invitation, &auth), Some("token".into()));
        }
        assert_eq!(pending_invitation(&invitation, &Auth::Restoring), None);
        assert_eq!(pending_invitation(&invitation, &exchanging), None);
    }

    #[test]
    fn invitation_timer_never_runs_on_other_routes() {
        for route in [Route::Landing, Route::Admin] {
            for auth in [Auth::Restoring, Auth::Anonymous] {
                assert_eq!(pending_invitation(&route, &auth), None);
            }
        }
    }

    #[test]
    fn auth_accessors_agree_for_every_variant() {
        let exchanging = |previous| Auth::Exchanging {
            ticket: Rc::new(()),
            previous,
            reconcile: false,
            reconcile_revision: 0,
        };
        let participant = session(Role::Participant);
        for auth in [
            Auth::Restoring,
            Auth::Anonymous,
            Auth::Authenticated(participant.clone()),
            exchanging(None),
            exchanging(Some(participant.clone())),
        ] {
            assert_eq!(auth.user().as_ref(), auth.visible_user());
            assert_eq!(
                auth.session().map(|session| session.user.clone()),
                auth.user()
            );
        }
    }

    #[test]
    fn session_id_survives_exchange_of_the_same_session() {
        let previous = session(Role::Participant);
        let exchanging = Auth::Exchanging {
            ticket: Rc::new(()),
            previous: Some(previous.clone()),
            reconcile: false,
            reconcile_revision: 0,
        };
        let id = |auth: &Auth| auth.session().map(|session| session.id);
        assert_eq!(id(&Auth::Authenticated(previous.clone())), id(&exchanging));
    }
}
