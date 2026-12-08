//! Админка: рабочая область.

use crate::data::fetch_campaign_participants;
use crate::dialog::admin_dialog_signal;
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
        .future(map_ref! {
            let selected_id = state.admin.selected_id.signal_cloned(),
            let refresh = state.admin.selection_refresh.signal() =>
                ((*selected_id).clone(), *refresh)
        }.map_future(clone!(state => move |(selected_id, _refresh): (Option<String>, ())| {
            let state = state.clone();
            async move {
                if let Some(campaign_id) = selected_id {
                    fetch_campaign_participants(state, &campaign_id).await;
                }
            }
        })).for_each(|_| async {}))
        .after_inserted(clone!(state => move |element| {
            crate::dialog::remember_dialog_fallback(&state, element);
        }))
        .after_removed(clone!(state => move |element| {
            crate::dialog::forget_dialog_fallback(&state, element);
        }))
        .attr("tabindex", "-1")
        .class(styles::shell(false))
        .child(admin_header(&state))
        .child_signal(crate::views::components::session_ended_notice(&state))
        .child(html!("div", {
            .class(styles::adm_workspace())
            .child(html!("div", {
                .class_signal(styles::adm_mobile_sidebar_hidden(), state.admin.selected_id.signal_ref(|selected| selected.is_some()))
                .child(sidebar(state.clone()))
            }))
            .child(html!("section", {
                .class(styles::adm_main())
                // dedupe: обновления онлайна не меняют `selected_id`, но панель (и её вкладка) пересобираться не должна.
                .child_signal(state.admin.selected_id.signal_ref(|selected| selected.is_some()).dedupe().map(clone!(state => move |selected| {
                    Some(if selected {
                        campaign_participants_panel(state.clone())
                    } else {
                        empty_state("Выберите кампанию", "Откройте кампанию в списке слева, чтобы увидеть участников и приглашения.")
                    })
                })))
                .child_signal(admin_dialog_signal(&state, "admin-links-dialog", clone!(state => move || {
                    // Намеренный снимок: это одноразовая пачка ссылок. Диалог нельзя закрыть иначе,
                    // чем «Готово», которое очищает `invite_urls`, поэтому живой сигнал опустошил бы его при закрытии.
                    let campaign_name = state.admin.selected_id.get_cloned().and_then(|id| {
                        state.admin.campaigns.lock_ref().iter()
                            .find(|campaign| campaign.id == id)
                            .map(|campaign| campaign.name.get_cloned())
                    }).unwrap_or_default();
                    links_dialog(&state, &campaign_name, state.admin.invite_urls.get_cloned())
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
                .child_signal(state.note.signal_cloned().map(clone!(state => move |note| {
                    (!note.is_empty()).then(|| html!("div", {
                        .class(styles::adm_notice())
                        .attr("data-testid", "status-note")
                        .attr("role", "status")
                        .style("display", "flex")
                        .style("align-items", "center")
                        .style("justify-content", "space-between")
                        .style("gap", "10px")
                        .child(html!("span", {.text(&note)}))
                        .child(html!("button", {
                            .class(styles::adm_item_button())
                            .attr("type", "button")
                            .attr("aria-label", "Скрыть уведомление")
                            .text("Скрыть")
                            .event(clone!(state => move |_: events::Click| state.note.set(String::new())))
                        }))
                    }))
                })))
            }))
        }))
    })
}
