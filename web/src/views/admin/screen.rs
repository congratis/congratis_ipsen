//! Админка: рабочая область.

use crate::prelude::*;
use crate::state::AppState;
use crate::styles;
use crate::views::admin::feedback::empty_state;
use crate::views::admin::header::admin_header;
use crate::views::admin::links_dialog::links_dialog;
use crate::views::admin::participants::campaign_participants_panel;
use crate::views::admin::sidebar::sidebar;

pub(crate) fn admin_screen(state: AppState) -> Dom {
    html!("main", {
        .class(styles::shell(false))
        .child(admin_header(&state))
        .child(html!("div", {
            .class(styles::adm_workspace())
            .child(html!("div", {
                .class_signal(
                    styles::adm_mobile_sidebar_hidden(),
                    state.admin.selected_campaign.signal_ref(|selected| selected.is_some()),
                )
                .child(sidebar(state.clone()))
            }))
            .child(html!("section", {
                .class(styles::adm_main())
                // dedupe: обновления онлайна меняют `selected_campaign`, но панель (и её вкладка) пересобираться не должна.
                .child_signal(state.admin.selected_campaign.signal_ref(|selected| selected.is_some()).dedupe().map(clone!(state => move |selected| {
                    Some(if selected {
                        campaign_participants_panel(state.clone())
                    } else {
                        empty_state("Выберите кампанию", "Откройте кампанию в списке слева, чтобы увидеть участников и приглашения.")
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
