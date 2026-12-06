//! Админка: рабочая область.

use crate::data::load_campaign_participants_at_revision;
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
        .future(state.admin.selected_id.signal_cloned().dedupe_cloned().map_future(clone!(state => move |selected_id| {
            let state = state.clone();
            async move {
                let revision = state.admin.campaign_participants_revision.get().wrapping_add(1);
                state.admin.campaign_participants_revision.set(revision);
                state.admin.campaign_links_revision.set(state.admin.campaign_links_revision.get().wrapping_add(1));
                state.admin.campaign_participants.lock_mut().clear();
                state.admin.campaign_participants_status.set(crate::state::Remote::Loading);
                state.admin.campaign_links.set(crate::state::Remote::Loading);
                if let Some(campaign_id) = selected_id {
                    load_campaign_participants_at_revision(state, &campaign_id, revision).await;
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
                    links_dialog(&state, state.admin.invite_urls.get_cloned())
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
