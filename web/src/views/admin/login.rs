//! Админка: вход.

use crate::api::post_json;
use crate::auth_flow::sign_in_may_have_changed_cookie;
use crate::prelude::*;
use crate::session::{complete_admin_login, reconcile_cookie_after_auth_post};
use crate::state::AppState;
use crate::styles;
use crate::util::set_note;
use crate::views::components::field;

pub(crate) fn admin_login(state: AppState) -> Dom {
    html!("main", {
        .class(styles::shell(false))
        .child(html!("div", {
            .class(styles::eyebrow())
            .text("CONGRATIS · ADMIN")
        }))
        .child(html!("h1", {
            .text("Вход в ")
            .child(html!("span", {.text("админку")}))
        }))
        .child(html!("section", {
            .class(styles::panel())
            .child(html!("div", {
                .class(styles::kicker_center())
                .text("AUTHORIZED ACCESS")
            }))
            .child(field("Логин", "admin", state.admin.login.admin_name.clone(), false, None, None))
            .child(html!("label", {
                .text("Пароль")
                .child(html!("input", {
                    .attr("type", "password")
                    .attr("placeholder", "Пароль администратора")
                    .event(clone!(state => move |event: events::Input| {
                        if let Some(target) = event.target() {
                            if let Ok(input) = target.dyn_into::<HtmlInputElement>() {
                                state.admin.login.admin_password.set(input.value());
                            }
                        }
                    }))
                }))
            }))
            .child(html!("div", {
                .class(styles::note())
                .text_signal(state.note.signal_cloned())
            }))
            .child(html!("button", {
                .class(styles::primary_block(18))
                .text_signal(state.admin.login.logging_in.signal().map(|logging_in| {
                    if logging_in { "Входим…" } else { "Войти" }
                }))
                .event(clone!(state => move |_: events::Click| {
                    if state.admin.login.logging_in.replace(true) { return; }
                    let username = state.admin.login.admin_name.get_cloned();
                    let password = state.admin.login.admin_password.get_cloned();
                    let current = state.clone();
                    // Login mutates the server cookie. Keep it alive for the app
                    // lifetime; an auth transition must not cancel the POST waiter.
                    current.app_tasks.clone().spawn(async move {
                        let body = serde_json::json!({
                            "username": username,
                            "password": password
                        });
                        let result = post_json::<User>("/api/auth/admin/login", &body, None).await;
                        // The browser's cookie may be the admin's now: every other tab must look again.
                        if sign_in_may_have_changed_cookie(&result) {
                            current.cookie_changed_here();
                        }
                        match result {
                            Ok(_) if current.auth.lock_ref().is_exchanging() => {
                                current.mark_auth_reconcile();
                                current.admin.login.admin_password.set(String::new());
                                current.admin.login.logging_in.set(false);
                            }
                            Ok(user) => {
                                current.admin.login.admin_password.set(String::new());
                                current.admin.login.logging_in.set(false);
                                complete_admin_login(&current, user);
                            }
                            Err(error) => {
                                current.admin.login.logging_in.set(false);
                                if current.auth.lock_ref().is_exchanging() {
                                    // Even an unreadable POST response may have applied Set-Cookie.
                                    current.mark_auth_reconcile();
                                } else if error.is_ambiguous() {
                                    reconcile_cookie_after_auth_post(&current);
                                    set_note(&current, error);
                                } else {
                                    set_note(&current, error);
                                }
                            }
                        }
                    });
                }))
            }))
        }))
        .child(html!("footer", {
            .text("Доступ только для администратора.")
        }))
    })
}
