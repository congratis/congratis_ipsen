//! Админка: вход.

use crate::api::post_json;
use crate::prelude::*;
use crate::styles;
use crate::session::load_session_data;
use crate::state::AppState;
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
            .child(field("Логин", "admin", state.admin.admin_name.clone(), false, None, None))
            .child(html!("label", {
                .text("Пароль")
                .child(html!("input", {
                    .attr("type", "password")
                    .attr("placeholder", "Пароль администратора")
                    .event(clone!(state => move |event: events::Input| {
                        if let Some(target) = event.target() {
                            if let Ok(input) = target.dyn_into::<HtmlInputElement>() {
                                state.admin.admin_password.set(input.value());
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
                .text_signal(state.admin.logging_in.signal().map(|logging_in| {
                    if logging_in { "Входим…" } else { "Войти" }
                }))
                .event(clone!(state => move |_: events::Click| {
                    if state.admin.logging_in.replace(true) { return; }
                    let username = state.admin.admin_name.get_cloned();
                    let password = state.admin.admin_password.get_cloned();
                    let current = state.clone();
                    spawn_local(async move {
                        let body = serde_json::json!({
                            "username": username,
                            "password": password
                        });
                        match post_json::<User>("/api/auth/admin/login", &body, None).await {
                            Ok(user) => {
                                set_note(&current, "");
                                current.admin.participants.set(None);
                                load_session_data(current.clone(), &user).await;
                                current.admin.admin_password.set(String::new());
                                current.user.set(Some(user));
                                current.admin.logging_in.set(false);
                            }
                            Err(error) => {
                                current.admin.logging_in.set(false);
                                set_note(&current, error);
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
