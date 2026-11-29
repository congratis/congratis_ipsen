//! Админка: кампании.

use crate::api::{delete_json, post_json};
use crate::data::{load_campaign_participants, load_campaigns};
use crate::models::{CampaignAdminItem, CreateCampaignResponse, InvitationLink};
use crate::prelude::*;
use crate::state::AppState;
use crate::styles;
use crate::util::set_note;
use crate::dialog::{close_dialog, open_dialog};

pub(crate) fn create_named_campaign_panel(state: AppState) -> Dom {
    html!("div", {
        .child(html!("button", {
            .class(styles::adm_new_campaign_button())
            .attr("type", "button")
            .text("+ Новая кампания")
            .event(|_: events::Click| open_dialog("admin-create-campaign-dialog"))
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

fn campaign_card(state: AppState, campaign: CampaignAdminItem) -> Dom {
    let id = campaign.id.clone();
    let name = campaign.name.clone();
    let protected = id == "legacy-default";
    let campaign_for_manage = campaign.clone();
    html!("article", {
        .class(styles::adm_item())
        .attr("data-testid", "admin-item")
        .child(html!("div", {\n            .style("display", "flex")\n            .style("align-items", "center")\n            .style("justify-content", "space-between")\n            .style("gap", "8px")\n            .child(html!("strong", {.class(styles::adm_item_name()).text(&campaign.name)}))\n            .apply_if(protected, |b| b.child(html!("span", {.class(styles::adm_system_badge()).text("Системная")})))\n        }))
        .child(html!("small", {.class(styles::adm_item_note()).text(&format!("Участников: {} · Онлайн: {} · Поздравлений: {}", campaign.participant_count, campaign.online_count, campaign.submitted_count))}))
        .child(html!("small", {.class(styles::adm_item_note()).text(if protected { "Системная кампания — удаление запрещено" } else { "Кампания доступна для управления" })}))
        .child(html!("button", {
            .class(styles::adm_item_button())
            .text("Участники и приглашения")
            .event(clone!(state => move |_: events::Click| {
                state.admin.selected_campaign.set(Some(campaign_for_manage.clone()));
                state.admin.campaign_invite_count.set("5".into());
                let current = state.clone();
                let campaign_id = campaign_for_manage.id.clone();
                spawn_local(async move { load_campaign_participants(current, &campaign_id).await; });
            }))
        }))
        .child(if protected {
            html!("span", {.class(styles::muted()).text("Удаление запрещено")})
        } else {
            html!("button", {
                .class(styles::adm_item_button())
                .text("Удалить кампанию")
                .event(clone!(state => move |_: events::Click| {
                    let prompt = format!("Удаление кампании «{name}» необратимо удалит её приглашения, участников, сессии и поздравления.\n\nВведите точное название кампании для подтверждения:");
                    let confirmation = web_sys::window().and_then(|window| window.prompt_with_message(&prompt).ok()).flatten();
                    let Some(confirmation) = confirmation else { return; };
                    let csrf = state.csrf();
                    let current = state.clone();
                    let path = format!("/api/admin/campaigns/{id}");
                    let deleted_name = name.clone();
                    let deleted_id = id.clone();
                    spawn_local(async move {
                        let body = serde_json::json!({ "confirm_name": confirmation });
                        match delete_json(&path, &body, &csrf).await {
                            Ok(()) => {
                                if current.admin.selected_campaign.lock_ref().as_ref().is_some_and(|item| item.id == deleted_id) {
                                    current.admin.selected_campaign.set(None);
                                    current.admin.campaign_participants.set(None);
                                }
                                set_note(&current, format!("Кампания «{deleted_name}» удалена."));
                                load_campaigns(current.clone()).await;
                            }
                            Err(error) => set_note(&current, error),
                        }
                    });
                }))
            })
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
                Some(items) if items.is_empty() => html!("p", {.class(styles::muted()).text("Кампании не найдены.")}),
                Some(items) => {
                    let filtered = filter_campaigns(&items, &query);
                    if filtered.is_empty() {
                        html!("p", {.class(styles::muted()).text("По запросу ничего не найдено.")})
                    } else {
                        html!("div", {
                            .class(styles::adm_campaign_grid())
                            .children(filtered.into_iter().map(clone!(state => move |campaign| campaign_card(state.clone(), campaign))))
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
