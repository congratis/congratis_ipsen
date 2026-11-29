//! Админка: главный экран.

use crate::data::{load_campaigns, load_participants};
use crate::prelude::*;
use crate::state::AppState;
use crate::views::admin::campaigns::{campaigns_panel, create_named_campaign_panel};
use crate::views::admin::participants::{campaign_participants_panel, participants_grid};
use crate::prelude::*;

pub(crate) fn admin_screen(state: AppState) -> Dom {
    html!("main", {
        .class("shell")
        .child(html!("div", {
            .class("eyebrow")
            .text("CONGRATIS · CONTROL ROOM")
        }))
        .child(html!("h1", {
            .text("Панель ")
            .child(html!("span", {.text("администратора")}))
        }))
        .child(html!("p", {
            .class("lead")
            .text("Управление приглашениями и статусом участников кампании.")
        }))
        .child(html!("div", {
            .class("toolbar")
            .child(html!("button", {
                .class("secondary")
                .text("К ёлке")
                .event(|_: events::Click| {
                    routing::go_to_url("/");
                })
            }))
            .child(html!("button", {
                .class("secondary")
                .text("Обновить")
                .event(clone!(state => move |_: events::Click| {
                    let current = state.clone();
                    spawn_local(async move {
                        load_participants(current.clone()).await;
                        load_campaigns(current).await;
                    });
                }))
            }))
        }))
        .child(create_named_campaign_panel(state.clone()))
        .child(campaigns_panel(state.clone()))
        .child(campaign_participants_panel(state.clone()))
        .child_signal(state.participants.signal_cloned().map(clone!(state => move |participants| {
            Some(match participants {
                None => html!("section", {
                    .class("panel")
                    .attr("aria-busy", "true")
                    .child(html!("p", {.class("muted").text("Загружаем участников…")}))
                }),
                Some(list) if list.is_empty() => html!("section", {
                    .class("panel")
                    .child(html!("p", {
                        .class("muted")
                        .text("В системной кампании пока нет участников. Создайте отдельную кампанию в форме выше.")
                    }))
                }),
                Some(list) => {
                    let refresh: Rc<dyn Fn(AppState)> = Rc::new(|current| {
                        spawn_local(async move { load_participants(current).await; });
                    });
                    participants_grid(
                        state.clone(),
                        list,
                        "/api/admin/invitations".to_owned(),
                        refresh,
                        false,
                    )
                },
            })
        })))
        .child_signal(state.invite_urls.signal_cloned().map(|links| {
            if links.is_empty() {
                None
            } else {
                Some(html!("section", {
                    .class("admin-invite-list")
                    .child(html!("h2", {.text("Одноразовые ссылки кампании")}))
                    .child(html!("p", {
                        .class("muted")
                        .text("Скопируй и сохрани каждую ссылку сейчас. После закрытия страницы восстановить токены нельзя.")
                    }))
                    .children(links.into_iter().map(|invite| {
                        html!("label", {
                            .text(&format!("Шар №{}", invite.ornament_number))
                            .child(html!("input", {
                                .attr("type", "url")
                                .attr("readonly", "")
                                .attr("aria-label", &format!("Ссылка для шара №{}", invite.ornament_number))
                                .prop("value", &invite.url)
                                .event(|event: events::Click| {
                                    if let Some(target) = event.target() {
                                        if let Ok(input) = target.dyn_into::<HtmlInputElement>() { input.select(); }
                                    }
                                })
                            }))
                        })
                    }))
                }))
            }
        }))
        .child_signal(state.invite_url.signal_cloned().map(|url| {
            if url.is_empty() {
                None
            } else {
                Some(html!("div", {
                    .class("admin-invite")
                    .child(html!("p", {
                        .text("Одноразовая ссылка. Нажми на поле, чтобы выделить её, затем скопируй.")
                    }))
                    .child(html!("input", {
                        .attr("type", "url")
                        .attr("readonly", "")
                        .attr("aria-label", "Одноразовая ссылка-приглашение")
                        .prop("value", &url)
                        .event(|event: events::Click| {
                            if let Some(target) = event.target() {
                                if let Ok(input) = target.dyn_into::<HtmlInputElement>() {
                                    input.select();
                                }
                            }
                        })
                    }))
                }))
            }
        }))
        .child(html!("div", {
            .class("note")
            .text_signal(state.note.signal_cloned())
        }))
        .child(html!("footer", {
            .text("Ссылки-приглашения показываются только один раз. Сохраните их сразу после выпуска.")
        }))
    })
}
