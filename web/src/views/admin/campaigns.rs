//! Админка: кампании.

use crate::api::{delete_json, post_json};
use crate::data::{load_campaign_participants, load_campaigns};
use crate::models::{CampaignAdminItem, CreateCampaignResponse, InvitationLink};
use crate::prelude::*;
use crate::state::AppState;
use crate::styles;
use crate::util::set_note;
use crate::dialog::{close_dialog, open_dialog, open_dialog_owned, remember_dialog_trigger};

pub(crate) fn create_named_campaign_panel(state: AppState) -> Dom {
    html!("div", {
        .child(html!("button", {
            .class(styles::adm_new_campaign_button())
            .attr("type", "button")
            .text("+ Новая кампания")
            .event(clone!(state => move |event: events::Click| { remember_dialog_trigger(&state, &event); open_dialog("admin-create-campaign-dialog"); }))
        }))
        .child(html!("dialog", {
            .class(styles::overlay())
            .attr("id", "admin-create-campaign-dialog")
            .attr("aria-labelledby", "admin-create-campaign-title")
            .child(html!("section", {
                .class(styles::adm_dialog_box())
                .child(html!("button", {
                    .class(styles::close())
                    .attr("type", "button")
                    .attr("aria-label", "Закрыть создание кампании")
                    .text("×")
                    .event(clone!(state => move |_: events::Click| { close_dialog(&state, "admin-create-campaign-dialog"); }))
                }))
                .child(html!("div", {.class(styles::kicker_center()).text("NEW CAMPAIGN")}))
                .child(html!("h2", {
                    .class(styles::adm_create_title())
                    .attr("id", "admin-create-campaign-title")
                    .text("Создать кампанию")
                }))
                .child(html!("label", {
                    .class(styles::adm_list_label())
                    .text("Название кампании")
                    .child(html!("input", {
                        .class(styles::adm_list_input())
                        .attr("type", "text").attr("maxlength", "100")
                        .attr("aria-label", "Название кампании")
                        .prop("value", &state.admin.campaign_name.get_cloned())
                        .event(clone!(state => move |event: events::Input| {
                            if let Some(input) = event.target().and_then(|target| target.dyn_into::<HtmlInputElement>().ok()) {
                                state.admin.campaign_name.set(input.value());
                            }
                        }))
                    }))
                }))
                .child(html!("label", {
                    .class(styles::adm_list_label())
                    .text("Количество участников (от 1 до 35)")
                    .child(html!("input", {
                        .class(styles::adm_list_input())
                        .attr("type", "number").attr("min", "1").attr("max", "35").attr("step", "1")
                        .attr("aria-label", "Размер новой кампании")
                        .prop("value", &state.admin.campaign_size.get_cloned())
                        .event(clone!(state => move |event: events::Input| {
                            if let Some(input) = event.target().and_then(|target| target.dyn_into::<HtmlInputElement>().ok()) {
                                state.admin.campaign_size.set(input.value());
                            }
                        }))
                    }))
                }))
                .child(html!("button", {
                    .class(styles::primary_block(16))
                    .text_signal(state.admin.campaign_creating.signal().map(|creating| if creating { "Создаём кампанию…" } else { "Создать кампанию" }))
                    .event(clone!(state => move |_: events::Click| {
                        if state.admin.campaign_creating.get() { return; }
                        let name = state.admin.campaign_name.get_cloned();
                        if name.trim().is_empty() || name.chars().count() > 100 {
                            set_note(&state, "Название должно содержать от 1 до 100 символов"); return;
                        }
                        let count = match state.admin.campaign_size.get_cloned().parse::<i16>() {
                            Ok(count) if (1..=35).contains(&count) => count,
                            _ => { set_note(&state, "Количество участников должно быть от 1 до 35"); return; }
                        };
                        state.admin.campaign_creating.set(true);
                        let csrf = state.csrf();
                        let current = state.clone();
                        spawn_local(async move {
                            let body = serde_json::json!({ "name": name, "participant_count": count });
                            match post_json::<CreateCampaignResponse>("/api/admin/campaigns", &body, Some(&csrf)).await {
                                Ok(created) => {
                                    let origin = web_sys::window().map(|window| window.location().origin().unwrap_or_default()).unwrap_or_default();
                                    let links = created.invitations.into_iter().map(|invitation| InvitationLink {
                                        ornament_number: invitation.ornament_number,
                                        url: format!("{origin}/#invite={}", invitation.token),
                                    }).collect();
                                    current.admin.invite_urls.set(links);
                                    open_dialog("admin-links-dialog");
                                    current.admin.campaign_name.set(String::new());
                                    set_note(&current, format!("Кампания «{}» создана. Сохраните одноразовые ссылки.", created.campaign.name));
                                    load_campaigns(current.clone()).await;
                                    close_dialog(&current, "admin-create-campaign-dialog");
                                }
                                Err(error) => set_note(&current, error),
                            }
                            current.admin.campaign_creating.set(false);
                        });
                    }))
                }))
            }))
        }))
    })
}


fn delete_campaign_dialog(state: &AppState, campaign_id: &str, campaign_name: &str) -> Dom {
    let state = state.clone();
    let campaign_id = campaign_id.to_owned();
    let campaign_name = campaign_name.to_owned();
    let dialog_id = format!("delete-campaign-{campaign_id}");
    let title_id = format!("{dialog_id}-title");
    let confirmation = Mutable::new(String::new());
    html!("div", {
        .child(html!("button", {
            .class(styles::adm_item_button())
            .attr("type", "button")
            .text("Удалить кампанию…")
            .event(clone!(state, dialog_id => move |event: events::Click| { remember_dialog_trigger(&state, &event); open_dialog_owned(dialog_id.clone()); }))
        }))
        .child(html!("dialog", {
            .class(styles::overlay())
            .attr("id", &dialog_id)
            .attr("aria-labelledby", &title_id)
            .event(clone!(state, dialog_id => move |event: events::KeyDown| {
                if event.key() == "Escape" {
                    event.prevent_default();
                    close_dialog(&state, &dialog_id);
                }
            }))
            .child(html!("section", {
                .class(styles::adm_dialog_box())
                .child(html!("button", {
                    .class(styles::close())
                    .attr("type", "button")
                    .attr("aria-label", "Закрыть удаление кампании")
                    .text("×")
                    .event(clone!(state, dialog_id => move |_: events::Click| close_dialog(&state, &dialog_id)))
                }))
                .child(html!("div", {.class(styles::kicker_center()).text("DANGER ZONE")}))
                .child(html!("h2", {
                    .class(styles::adm_create_title())
                    .attr("id", &title_id)
                    .text("Удалить кампанию?")
                }))
                .child(html!("p", {
                    .class(styles::muted())
                    .text("Будут безвозвратно удалены приглашения, участники, сессии, поздравления и фотографии этой кампании.")
                }))
                .child(html!("label", {
                    .class(styles::adm_list_label())
                    .text(&format!("Для подтверждения введи название: {campaign_name}"))
                    .child(html!("input", {
                        .class(styles::adm_list_input())
                        .attr("type", "text")
                        .attr("autocomplete", "off")
                        .attr("aria-label", "Подтверждение названия кампании")
                        .prop("value", &confirmation.get_cloned())
                        .event(clone!(confirmation => move |event: events::Input| {
                            if let Some(input) = event.target().and_then(|target| target.dyn_into::<HtmlInputElement>().ok()) {
                                confirmation.set(input.value());
                            }
                        }))
                    }))
                }))
                .child(html!("button", {
                    .class(styles::adm_danger_button())
                    .attr("type", "button")
                    .text("Удалить без возможности восстановления")
                    .event(clone!(state, dialog_id, campaign_id, campaign_name, confirmation => move |_: events::Click| {
                        if confirmation.get_cloned() != campaign_name {
                            set_note(&state, "Название кампании не совпадает");
                            return;
                        }
                        let csrf = state.csrf();
                        let current = state.clone();
                        let path = format!("/api/admin/campaigns/{campaign_id}");
                        let deleted_id = campaign_id.clone();
                        let deleted_name = campaign_name.clone();
                        let dialog_id = dialog_id.clone();
                        spawn_local(async move {
                            let body = serde_json::json!({ "confirm_name": deleted_name });
                            match delete_json(&path, &body, &csrf).await {
                                Ok(()) => {
                                    if current.admin.selected_campaign.lock_ref().as_ref().is_some_and(|item| item.id == deleted_id) {
                                        current.admin.selected_campaign.set(None);
                                        current.admin.campaign_participants.set(None);
                                    }
                                    close_dialog(&current, &dialog_id);
                                    set_note(&current, format!("Кампания «{deleted_name}» удалена."));
                                    load_campaigns(current.clone()).await;
                                }
                                Err(error) => set_note(&current, error),
                            }
                        });
                    }))
                }))
            }))
        }))
    })
}

fn campaign_card(state: AppState, campaign: CampaignAdminItem) -> Dom {
    let id = campaign.id.clone();
    let name = campaign.name.clone();
    let protected = id == "legacy-default";
    let campaign_for_manage = campaign.clone();
    html!("article", {
        .class(styles::adm_item())
        .attr("data-testid", "admin-item")
        .child(html!("div", {
            .style("display", "flex")
            .style("align-items", "center")
            .style("justify-content", "space-between")
            .style("gap", "8px")
            .child(html!("strong", {.class(styles::adm_item_name()).text(&campaign.name)}))
            .apply_if(protected, |b| b.child(html!("span", {.class(styles::adm_system_badge()).text("Системная")})))
        }))
        .child(html!("small", {.class(styles::adm_item_note()).text(&format!("Участников: {} · Онлайн: {} · Поздравлений: {}", campaign.participant_count, campaign.online_count, campaign.submitted_count))}))
        .child(html!("small", {.class(styles::adm_item_note()).text(if protected { "Системная кампания — удаление запрещено" } else { "Кампания доступна для управления" })}))
        .child(html!("button", {
            .class(styles::adm_item_button())
            .text("Участники и приглашения")
            .event(clone!(state => move |_: events::Click| {
                state.admin.selected_campaign.set(Some(campaign_for_manage.clone()));
                state.admin.campaign_invite_count.set("5".into());
                state.admin.participant_filter.set(crate::state::ParticipantFilter::All);
                let current = state.clone();
                let campaign_id = campaign_for_manage.id.clone();
                spawn_local(async move { load_campaign_participants(current, &campaign_id).await; });
            }))
        }))
        .child(if protected {
            html!("span", {.class(styles::muted()).text("Удаление запрещено")})
        } else {
            delete_campaign_dialog(&state, &id, &name)
        })
    })
}

pub(crate) fn campaigns_panel(state: AppState, search: Mutable<String>) -> Dom {
    html!("section", {
        .class(styles::adm_campaign_list())
        .child(html!("h2", {.class(styles::adm_list_title()).text("Кампании")}))
        .child(html!("input", {
            .class(styles::adm_search_input())
            .attr("type", "search")
            .attr("placeholder", "Поиск кампании")
            .attr("aria-label", "Поиск кампании")
            .prop("value", &search.get_cloned())
            .event(clone!(search => move |event: events::Input| {
                if let Some(input) = event.target().and_then(|target| target.dyn_into::<HtmlInputElement>().ok()) {
                    search.set(input.value());
                }
            }))
        }))
        .child_signal(map_ref! {
            let campaigns = state.admin.campaigns.signal_cloned(),
            let query = search.signal_cloned() => (campaigns, query)
        }.map(clone!(state => move |(campaigns, query)| {
            Some(match campaigns {
                None => html!("p", {.class(styles::muted()).text("Загружаем кампании…")}),
                Some(items) if items.is_empty() => crate::views::admin::feedback::empty_state("Пока нет кампаний", "Создай новую кампанию, чтобы выпустить персональные приглашения."),
                Some(items) => {
                    let filtered = filter_campaigns(&items, &query);
                    if filtered.is_empty() {
                        crate::views::admin::feedback::empty_state("Ничего не найдено", "Измени поисковый запрос или очисти поле поиска.")
                    } else {
                        let cards = filtered.into_iter()
                            .map(|campaign| campaign_card(state.clone(), campaign))
                            .collect::<Vec<_>>();
                        html!("div", {
                            .class(styles::adm_campaign_grid())
                            .children(cards)
                        })
                    }
                }
            })
        })))
    })
}

/// Фильтрует кампании по имени без изменения исходного списка.
pub(crate) fn filter_campaigns(items: &[CampaignAdminItem], query: &str) -> Vec<CampaignAdminItem> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return items.to_vec();
    }
    items
        .iter()
        .filter(|campaign| campaign.name.to_lowercase().contains(&query))
        .cloned()
        .collect()
}
