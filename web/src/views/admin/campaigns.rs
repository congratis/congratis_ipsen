//! Админка: кампании.

use crate::api::{delete_json, post_json};
use crate::data::{load_campaign_participants, load_campaigns};
use crate::dialog::{close_dialog, open_dialog, open_dialog_owned, remember_dialog_trigger};
use crate::models::{CampaignAdminItem, CreateCampaignResponse, InvitationLink};
use crate::prelude::*;
use crate::state::AppState;
use crate::styles;
use crate::util::set_note;

pub(crate) fn create_named_campaign_panel(state: AppState) -> Dom {
    let name_error = Mutable::new(None::<String>);
    let size_error = Mutable::new(None::<String>);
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
            .attr("aria-modal", "true")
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
                .child(html!("div", {.class(styles::kicker_center()).text("НОВАЯ КАМПАНИЯ")}))
                .child(html!("h2", {
                    .class(styles::adm_create_title())
                    .attr("id", "admin-create-campaign-title")
                    .text("Новая кампания")
                }))
                .child(html!("p", {
                    .class(styles::muted())
                    .text("Каждому участнику будет выдана личная ссылка.")
                }))
                .child(html!("label", {
                    .class(styles::adm_list_label())
                    .text("Название кампании")
                    .child(html!("input", {
                        .class(styles::adm_list_input())
                        .attr("type", "text").attr("maxlength", "100")
                        .attr("aria-label", "Название кампании")
                        .attr("aria-describedby", "admin-campaign-name-error")
                        .attr_signal("aria-invalid", name_error.signal_cloned().map(|error| if error.is_some() { "true" } else { "false" }))
                        .prop("value", &state.admin.campaign_name.get_cloned())
                        .event(clone!(state, name_error => move |event: events::Input| {
                            if let Some(input) = event.target().and_then(|target| target.dyn_into::<HtmlInputElement>().ok()) {
                                state.admin.campaign_name.set(input.value());
                                name_error.set(None);
                            }
                        }))
                    }))
                    .child_signal(name_error.signal_cloned().map(|error| error.map(|message| html!("span", {
                        .class(styles::adm_notice())
                        .style("display", "block")
                        .attr("id", "admin-campaign-name-error")
                        .attr("role", "alert")
                        .text(&message)
                    }))))
                }))
                .child(html!("div", {
                    .class(styles::adm_list_label())
                    .child(html!("span", {.text("Количество участников")}))
                    .child(html!("div", {
                        .style("display", "flex")
                        .style("align-items", "center")
                        .style("gap", "10px")
                        .child(html!("button", {
                            .class(styles::adm_item_button())
                            .attr("type", "button")
                            .attr("aria-label", "Уменьшить количество участников")
                            .prop_signal("disabled", state.admin.campaign_size.signal_cloned().map(|value| value.parse::<i16>().unwrap_or(20) <= 1))
                            .text("−")
                            .event(clone!(state => move |_: events::Click| {
                                let current = state.admin.campaign_size.get_cloned().parse::<i16>().unwrap_or(20);
                                state.admin.campaign_size.set(current.saturating_sub(1).max(1).to_string());
                            }))
                        }))
                        .child(html!("output", {
                            .style("min-width", "64px")
                            .style("text-align", "center")
                            .style("font-size", "22px")
                            .style("font-weight", "700")
                            .attr("aria-live", "polite")
                            .text_signal(state.admin.campaign_size.signal_cloned())
                        }))
                        .child(html!("button", {
                            .class(styles::adm_item_button())
                            .attr("type", "button")
                            .attr("aria-label", "Увеличить количество участников")
                            .prop_signal("disabled", state.admin.campaign_size.signal_cloned().map(|value| value.parse::<i16>().unwrap_or(20) >= 35))
                            .text("+")
                            .event(clone!(state => move |_: events::Click| {
                                let current = state.admin.campaign_size.get_cloned().parse::<i16>().unwrap_or(20);
                                state.admin.campaign_size.set(current.saturating_add(1).min(35).to_string());
                            }))
                        }))
                        .child(html!("span", {.class(styles::muted()).text("от 1 до 35")}))
                    }))
                    .child_signal(size_error.signal_cloned().map(|error| error.map(|message| html!("span", {
                        .class(styles::adm_notice())
                        .style("display", "block")
                        .attr("role", "alert")
                        .text(&message)
                    }))))
                }))
                .child(html!("div", {
                    .style("margin-top", "4px")
                    .child(html!("p", {
                        .class(styles::muted())
                        .text_signal(state.admin.campaign_size.signal_cloned().map(|value| {
                            format!("Так будет выглядеть ёлка: {value} шаров")
                        }))
                    }))
                    .child_signal(state.admin.campaign_size.signal_cloned().map(|value| {
                        let count = value.parse::<usize>().unwrap_or(20).clamp(1, 35);
                        Some(html!("div", {
                            .style("display", "flex")
                            .style("flex-wrap", "wrap")
                            .style("gap", "6px")
                            .children((0..count).map(|_| html!("span", {
                                .style("width", "12px")
                                .style("height", "12px")
                                .style("border-radius", "50%")
                                .style("background", "radial-gradient(circle at 30% 25%,#fff2c2,#e8bd65 48%,#a87328)")
                            })))
                        }))
                    }))
                }))
                .child(html!("p", {
                    .style("margin", "0")
                    .style("padding", "10px 12px")
                    .style("border", "1px solid #e8c77b66")
                    .style("border-radius", "10px")
                    .style("background", "#3b301044")
                    .style("color", "#f2d98f")
                    .text("Ссылки показываются один раз. Скопируйте их или скачайте CSV сразу после создания.")
                }))
                .child(html!("div", {
                    .style("display", "flex")
                    .style("justify-content", "flex-end")
                    .style("gap", "10px")
                    .style("margin-top", "8px")
                    .child(html!("button", {
                        .class(styles::adm_item_button())
                        .attr("type", "button")
                        .text("Отмена")
                        .event(clone!(state => move |_: events::Click| close_dialog(&state, "admin-create-campaign-dialog")))
                    }))
                    .child(html!("button", {
                        .class(styles::primary())
                        .text_signal(state.admin.campaign_creating.signal().map(|creating| if creating { "Создаём…" } else { "Создать и получить ссылки" }))
                        .event(clone!(state, name_error, size_error => move |_: events::Click| {
                            if state.admin.campaign_creating.get() { return; }
                            name_error.set(None);
                            size_error.set(None);
                            let name = state.admin.campaign_name.get_cloned();
                            if name.trim().is_empty() || name.chars().count() > 100 {
                                name_error.set(Some("Введите название: от 1 до 100 символов".into()));
                                return;
                            }
                            let count = match state.admin.campaign_size.get_cloned().parse::<i16>() {
                                Ok(count) if (1..=35).contains(&count) => count,
                                _ => {
                                    size_error.set(Some("Укажите число от 1 до 35".into()));
                                    return;
                                }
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
        }))
    })
}

pub(crate) fn delete_campaign_dialog(state: &AppState, campaign: &CampaignAdminItem) -> Dom {
    let state = state.clone();
    let campaign_id = campaign.id.clone();
    let campaign_name = campaign.name.clone();
    let invitation_count = campaign.participant_count;
    let participants = state.admin.campaign_participants.get_cloned();
    let greeting_count = participants
        .as_ref()
        .map(|items| items.iter().filter(|item| item.submitted).count())
        .unwrap_or(campaign.submitted_count);
    let photo_count = participants
        .as_ref()
        .map(|items| {
            items
                .iter()
                .filter(|item| item.avatar_filename.is_some())
                .count()
        })
        .unwrap_or(0);
    let likes = participants
        .as_ref()
        .map(|items| items.iter().map(|item| item.like_count).sum::<usize>())
        .unwrap_or(0);
    let dialog_id = format!("delete-campaign-{campaign_id}");
    let title_id = format!("{dialog_id}-title");
    let confirmation = Mutable::new(String::new());
    let confirmation_error = Mutable::new(None::<String>);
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
            .attr("aria-modal", "true")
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
                .child(html!("div", {.class(styles::kicker_center()).text("ОПАСНАЯ ЗОНА")}))
                .child(html!("h2", {
                    .class(styles::adm_create_title())
                    .attr("id", &title_id)
                    .text("Удалить кампанию?")
                }))
                .child(html!("p", {
                    .class(styles::muted())
                    .text(&format!("«{campaign_name}» будет удалена безвозвратно."))
                }))
                .child(html!("ul", {
                    .style("margin", "0")
                    .style("padding-left", "20px")
                    .style("display", "flex")
                    .style("flex-direction", "column")
                    .style("gap", "6px")
                    .style("text-align", "left")
                    .child(html!("li", {.text(&format!("{greeting_count} поздравлений"))}))
                    .child(html!("li", {.text(&format!("{photo_count} фотографий (файлы тоже удаляются)"))}))
                    .child(html!("li", {.text(&format!("{likes} лайков"))}))
                    .child(html!("li", {.text(&format!("{invitation_count} приглашений: все ссылки перестанут работать"))}))
                }))
                .child(html!("label", {
                    .class(styles::adm_list_label())
                    .text("Введите название кампании для подтверждения")
                    .child(html!("input", {
                        .class(styles::adm_list_input())
                        .attr("type", "text")
                        .attr("autocomplete", "off")
                        .attr("aria-label", "Подтверждение названия кампании")
                        .attr("aria-describedby", &format!("{dialog_id}-confirmation-error"))
                        .attr_signal("aria-invalid", confirmation_error.signal_cloned().map(|error| if error.is_some() { "true" } else { "false" }))
                        .prop("value", &confirmation.get_cloned())
                        .event(clone!(confirmation, confirmation_error => move |event: events::Input| {
                            if let Some(input) = event.target().and_then(|target| target.dyn_into::<HtmlInputElement>().ok()) {
                                confirmation.set(input.value());
                                confirmation_error.set(None);
                            }
                        }))
                    }))
                    .child_signal(confirmation_error.signal_cloned().map(clone!(dialog_id => move |error| error.map(|message| html!("span", {
                        .class(styles::adm_notice())
                        .style("display", "block")
                        .attr("id", &format!("{dialog_id}-confirmation-error"))
                        .attr("role", "alert")
                        .text(&message)
                    })))))
                }))
                .child(html!("div", {
                    .style("display", "flex")
                    .style("justify-content", "flex-end")
                    .style("gap", "10px")
                    .style("margin-top", "8px")
                    .child(html!("button", {
                        .class(styles::adm_item_button())
                        .attr("type", "button")
                        .text("Отмена")
                        .event(clone!(state, dialog_id => move |_: events::Click| close_dialog(&state, &dialog_id)))
                    }))
                    .child(html!("button", {
                        .class(styles::adm_danger_button())
                        .attr("type", "button")
                        .text("Удалить навсегда")
                        .event(clone!(state, dialog_id, campaign_id, campaign_name, confirmation, confirmation_error => move |_: events::Click| {
                            if confirmation.get_cloned() != campaign_name {
                                confirmation_error.set(Some("Название кампании не совпадает".into()));
                                return;
                            }
                            confirmation_error.set(None);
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
        }))
    })
}

fn campaign_card(state: AppState, campaign: CampaignAdminItem) -> Dom {
    let protected = campaign.id == "legacy-default";
    let campaign_id = campaign.id.clone();
    let campaign_for_manage = campaign.clone();
    let progress = campaign
        .submitted_count
        .saturating_mul(100)
        .checked_div(campaign.participant_count)
        .unwrap_or(0)
        .min(100);
    html!("article", {
        .class(styles::adm_item())
        .class_signal(styles::adm_item_selected(), state.admin.selected_campaign.signal_ref(move |selected| selected.as_ref().is_some_and(|item| item.id == campaign_id)))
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
        .child(html!("div", {
            .class(styles::adm_progress_track())
            .attr("role", "progressbar")
            .attr("aria-label", "Заполнение кампании")
            .attr("aria-valuemin", "0")
            .attr("aria-valuemax", "100")
            .attr("aria-valuenow", &progress.to_string())
            .child(html!("span", {
                .class(styles::adm_progress_fill())
                .style("width", &format!("{progress}%"))
            }))
        }))
        .child(html!("small", {.class(styles::adm_item_note()).text(&format!("Заполнено {progress}%"))}))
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
    })
}

pub(crate) fn campaigns_panel(state: AppState, search: Mutable<String>) -> Dom {
    html!("section", {
        .class(styles::adm_campaign_list())
        .child(html!("h2", {.class(styles::adm_list_title()).text("Кампании")}))
        .child_signal(map_ref! {
            let campaigns = state.admin.campaigns.signal_cloned(),
            let error = state.admin.campaigns_error.signal_cloned(),
            let hidden = state.admin.campaigns_error_hidden.signal() => (campaigns.clone(), error.clone(), *hidden)
        }.map(clone!(state => move |(campaigns, error, hidden)| {
            if campaigns.is_some() {
                error.as_ref().map(|error| {
                    let error = error.clone();
                    let retry_state = state.clone();
                    let hide_state = state.clone();
                    crate::views::admin::feedback::stale_data_notice(
                        "Не удалось обновить кампании",
                        error,
                        hidden,
                        move || {
                            let current = retry_state.clone();
                            spawn_local(async move { load_campaigns(current).await; });
                        },
                        move || hide_state.admin.campaigns_error_hidden.set(true),
                    )
                })
            } else {
                None
            }
        })))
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
            let query = search.signal_cloned(),
            let error = state.admin.campaigns_error.signal_cloned(),
            let hidden = state.admin.campaigns_error_hidden.signal() => (campaigns.clone(), query.clone(), error.clone(), *hidden)
        }.map(clone!(state => move |(campaigns, query, error, hidden)| {
            Some(match campaigns {
                None => {
                    if let Some(error) = error.as_ref() {
                        let error = error.clone();
                        let retry_state = state.clone();
                        let hide_state = state.clone();
                        crate::views::admin::feedback::load_error(
                            "Не удалось загрузить кампании",
                            error,
                            hidden,
                            move || {
                            let current = retry_state.clone();
                            spawn_local(async move { load_campaigns(current).await; });
                        },
                            move || hide_state.admin.campaigns_error_hidden.set(true),
                        )
                    } else {
                        html!("p", {.class(styles::muted()).text("Загружаем кампании…")})
                    }
                },
                Some(items) if items.is_empty() => html!("section", {
                    .class(styles::adm_empty_state())
                    .child(html!("strong", {.text("Пока нет кампаний")}))
                    .child(html!("p", {.text("Создай новую кампанию, чтобы выпустить персональные приглашения.")}))
                    .child(html!("button", {
                        .class(styles::primary())
                        .attr("type", "button")
                        .text("Создать первую кампанию")
                        .event(clone!(state => move |event: events::Click| {
                            remember_dialog_trigger(&state, &event);
                            open_dialog("admin-create-campaign-dialog");
                        }))
                    }))
                }),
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
