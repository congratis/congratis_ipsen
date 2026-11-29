//! Админка: главный экран.

use crate::data::{load_campaigns, load_participants};
use crate::prelude::*;
use crate::state::AppState;
use crate::styles;
use crate::views::admin::campaigns::{campaigns_panel, create_named_campaign_panel};
use crate::views::admin::participants::{campaign_participants_panel, participants_grid};

pub(crate) fn admin_screen(state: AppState) -> Dom {
    html!("main", {
        .class(styles::shell(false))
        .child(html!("div", {
            .class(styles::eyebrow())
            .text("CONGRATIS · CONTROL ROOM")
        }))
        .child(html!("h1", {
            .text("Панель ")
            .child(html!("span", {.text("администратора")}))
        }))
        .child(html!("p", {
            .class(styles::lead())
            .text("Управление приглашениями и статусом участников кампании.")
        }))
        .child(html!("div", {
            .class(styles::toolbar())
            .child(html!("button", {
                .class(styles::secondary())
                .text("К ёлке")
                .event(|_: events::Click| {
                    routing::go_to_url("/");
                })
            }))
            .child(html!("button", {
                .class(styles::secondary())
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
        .child_signal(state.admin.participants.signal_cloned().map(clone!(state => move |participants| {
            Some(match participants {
                None => html!("section", {
                    .class(styles::panel())
                    .attr("aria-busy", "true")
                    .child(html!("p", {.class(styles::muted()).text("Загружаем участников…")}))
                }),
                Some(list) if list.is_empty() => html!("section", {
                    .class(styles::panel())
                    .child(html!("p", {
                        .class(styles::muted())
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
        .child_signal(state.admin.invite_urls.signal_cloned().map(|links| {
            if links.is_empty() {
                None
            } else {
                Some(html!("section", {
                    .class(styles::admin_invite_list())
                    .child(html!("h2", {.class(styles::admin_list_title()).text("Одноразовые ссылки кампании")}))
                    .child(html!("p", {
                        .class(styles::muted())
                        .text("Скопируй и сохрани каждую ссылку сейчас. После закрытия страницы восстановить токены нельзя.")
                    }))
                    .children(links.into_iter().map(|invite| {
                        html!("label", {
                            .class(styles::admin_list_label())
                            .text(&format!("Шар №{}", invite.ornament_number))
                            .child(html!("input", {
                                .class(styles::admin_list_input())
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
        .child_signal(state.admin.invite_url.signal_cloned().map(|url| {
            if url.is_empty() {
                None
            } else {
                Some(html!("div", {
                    .class(styles::admin_invite())
                    .child(html!("p", {
                        .class(styles::admin_invite_text())
                        .text("Одноразовая ссылка. Нажми на поле, чтобы выделить её, затем скопируй.")
                    }))
                    .child(html!("input", {
                        .class(styles::admin_invite_input())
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
            .class(styles::note())
            .attr("data-testid", "status-note")
            .text_signal(state.note.signal_cloned())
        }))
        .child(html!("footer", {
            .text("Ссылки-приглашения показываются только один раз. Сохраните их сразу после выпуска.")
        }))
    })
}
