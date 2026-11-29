//! Админка: рабочая область.

use crate::data::{load_campaigns, load_participants};
use crate::prelude::*;
use crate::state::AppState;
use crate::styles;
use crate::views::admin::header::admin_header;
use crate::views::admin::participants::{campaign_participants_panel, participants_grid};
use crate::views::admin::sidebar::sidebar;

pub(crate) fn admin_screen(state: AppState) -> Dom {
    html!("main", {
        .class(styles::shell(false))
        .child(admin_header(&state))
        .child(html!("div", {
            .class(styles::adm_workspace())
            .child(sidebar(state.clone()))
            .child(html!("section", {
                .class(styles::adm_main())
                .child(html!("div", {
                    .style("display", "flex")
                    .style("align-items", "flex-start")
                    .style("justify-content", "space-between")
                    .style("gap", "16px")
                    .style("flex-wrap", "wrap")
                    .child(html!("div", {
                        .child(html!("div", {.class(styles::eyebrow()).text("CONGRATIS · CONTROL ROOM")}))
                        .child(html!("h1", {
                            .style("font-size", "clamp(28px,3vw,36px)")
                            .text("Панель ")
                            .child(html!("span", {.text("администратора")}))
                        }))
                        .child(html!("p", {
                            .class(styles::lead())
                            .text("Управление приглашениями и статусом участников кампании.")
                        }))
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
                .child_signal(state.admin.selected_campaign.signal_cloned().map(clone!(state => move |selected| {
                    Some(if selected.is_some() {
                        campaign_participants_panel(state.clone())
                    } else {
                        system_participants_panel(&state)
                    })
                })))
                .child_signal(state.admin.invite_urls.signal_cloned().map(|links| {
                    if links.is_empty() {
                        None
                    } else {
                        Some(html!("section", {
                            .class(styles::adm_invite_list())
                            .child(html!("h2", {.class(styles::adm_list_title()).text("Одноразовые ссылки кампании")}))
                            .child(html!("p", {
                                .class(styles::muted())
                                .text("Скопируй и сохрани каждую ссылку сейчас. После закрытия страницы восстановить токены нельзя.")
                            }))
                            .children(links.into_iter().map(|invite| {
                                html!("label", {
                                    .class(styles::adm_list_label())
                                    .text(&format!("Шар №{}", invite.ornament_number))
                                    .child(html!("input", {
                                        .class(styles::adm_list_input())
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
                            .class(styles::adm_invite())
                            .child(html!("p", {
                                .class(styles::adm_invite_text())
                                .text("Одноразовая ссылка. Нажми на поле, чтобы выделить её, затем скопируй.")
                            }))
                            .child(html!("input", {
                                .class(styles::adm_invite_input())
                                .attr("type", "url")
                                .attr("readonly", "")
                                .attr("aria-label", "Одноразовая ссылка-приглашение")
                                .prop("value", &url)
                                .event(|event: events::Click| {
                                    if let Some(target) = event.target() {
                                        if let Ok(input) = target.dyn_into::<HtmlInputElement>() { input.select(); }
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
            }))
        }))
    })
}

fn system_participants_panel(state: &AppState) -> Dom {
    let state = state.clone();
    html!("div", {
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
                        .text("В системной кампании пока нет участников.")
                    }))
                }),
                Some(list) => {
                    let refresh: Rc<dyn Fn(AppState)> = Rc::new(|current| {
                        spawn_local(async move { load_participants(current).await; });
                    });
                    participants_grid(state.clone(), list, "/api/admin/invitations".to_owned(), refresh, false, false)
                },
            })
        })))
    })
}
