//! Админка: рабочая область.

use crate::data::{load_campaigns, load_participants};
use crate::prelude::*;
use crate::state::AppState;
use crate::styles;
use crate::views::admin::header::admin_header;
use crate::views::admin::links_dialog::links_dialog;
use crate::views::admin::participants::{campaign_participants_panel, participants_table};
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
                .child_signal(state.admin.selected_campaign.signal_cloned().map(clone!(state => move |selected| {
                    Some(if selected.is_some() {
                        campaign_participants_panel(state.clone())
                    } else {
                        system_participants_panel(&state)
                    })
                })))
                .child_signal(state.admin.invite_urls.signal_cloned().map(clone!(state => move |links| {
                    (!links.is_empty()).then(|| links_dialog(&state, links))
                })))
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
                    .class(styles::adm_notice())
                    .attr("data-testid", "status-note")
                    .text_signal(state.note.signal_cloned())
                }))
            }))
        }))
    })
}

/// Заголовок системной кампании (без выбранной): тот же ритм, что у `campaign_detail`.
fn system_header(state: &AppState) -> Dom {
    html!("div", {
        .class(styles::adm_detail_header())
        .style("margin-bottom", "18px")
        .child(html!("div", {
            .child(html!("div", {.class(styles::eyebrow()).text("CAMPAIGN OVERVIEW")}))
            .child(html!("h1", {
                .style("font-size", "clamp(26px,3vw,34px)")
                .style("margin", "8px 0 4px")
                .text("Системная кампания")
            }))
            .child(html!("p", {
                .style("margin", "0")
                .style("color", "var(--muted)")
                .text("Участники системной кампании. Удалить её нельзя.")
            }))
        }))
        .child(html!("div", {
            .class(styles::adm_detail_actions())
            .child(html!("button", {
                .class(styles::adm_header_button())
                .attr("type", "button")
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
    })
}

fn system_participants_panel(state: &AppState) -> Dom {
    let state = state.clone();
    html!("div", {
        .child(system_header(&state))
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
                    participants_table(state.clone(), list, "/api/admin/invitations".to_owned(), refresh, true)
                },
            })
        })))
    })
}
