//! Админка: кампании.

use crate::api::admin as admin_api;
use crate::browser::invite_url;
use crate::data::{load_campaign_participants, load_campaigns};
use crate::dialog::{close_dialog, open_dialog, remember_dialog_trigger};
use crate::models::{CampaignAdminItem, CampaignStats, InvitationLink};
use crate::prelude::*;
use crate::state::AppState;
use crate::styles;
use crate::util::run;
use futures_signals::signal_map::SignalMapExt;
use crate::views::components::{admin_field, modal, FieldAttrs, ModalCfg};

fn step_button(value: &Mutable<i16>, delta: i16, min: i16, max: i16, label: &str) -> Dom {
    let symbol = if delta < 0 { "−" } else { "+" };
    let aria_label = label.to_owned();
    html!("button", {
        .class(styles::adm_item_button())
        .attr("type", "button")
        .attr("aria-label", &aria_label)
        .prop_signal("disabled", value.signal().map(move |current| {
            if delta < 0 { current <= min } else { current >= max }
        }))
        .text(symbol)
        .event(clone!(value => move |_: events::Click| {
            value.set((value.get() + delta).clamp(min, max));
        }))
    })
}

fn stepper(value: &Mutable<i16>, min: i16, max: i16, label: &'static str) -> Dom {
    html!("div", {
        .style("display", "flex")
        .style("align-items", "center")
        .style("gap", "10px")
        .child(step_button(value, -1, min, max, &format!("Уменьшить {label}")))
        .child(html!("output", {
            .style("min-width", "64px")
            .style("text-align", "center")
            .style("font-size", "22px")
            .style("font-weight", "700")
            .attr("aria-live", "polite")
            .text_signal(value.signal().map(|current| current.to_string()))
        }))
        .child(step_button(value, 1, min, max, &format!("Увеличить {label}")))
        .child(html!("span", {
            .class(styles::muted())
            .text(&format!("от {min} до {max}"))
        }))
    })
}

fn ornament_dots(count: usize) -> Dom {
    html!("div", {
        .style("display", "flex")
        .style("flex-wrap", "wrap")
        .style("gap", "6px")
        .children((0..count).map(|_| html!("span", {
            .style("width", "12px")
            .style("height", "12px")
            .style("border-radius", "50%")
            .style("background", "radial-gradient(circle at 30% 25%,#fff2c2,#e8bd65 48%,#a87328)")
        })))
    })
}

pub(crate) fn create_named_campaign_panel(state: AppState) -> Dom {
    let name_error = Mutable::new(None::<String>);
    html!("div", {
        .child(html!("button", {
            .class(styles::adm_new_campaign_button())
            .attr("type", "button")
            .text("+ Новая кампания")
            .event(clone!(state => move |event: events::Click| { remember_dialog_trigger(&state, &event); open_dialog("admin-create-campaign-dialog"); }))
        }))
        .child(modal(
            ModalCfg {
                id: "admin-create-campaign-dialog",
                title_id: "admin-create-campaign-title",
                close_label: Some("Закрыть создание кампании"),
                on_close: Some(Box::new(clone!(state => move || {
                    close_dialog(&state, "admin-create-campaign-dialog");
                }))),
                block_escape: false,
            },
            |close_button| html!("section", {
                .class(styles::adm_dialog_box())
                .children(close_button)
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
                .child(admin_field(
                    "Название кампании",
                    "admin-campaign-name",
                    &state.admin.campaign_form.campaign_name,
                    &name_error,
                    FieldAttrs {
                        input_type: "text",
                        max_length: Some("100"),
                        autocomplete: Some("off"),
                    },
                ))
                .child(html!("div", {
                    .class(styles::adm_list_label())
                    .child(html!("span", {.text("Количество участников")}))
                    .child(stepper(
                        &state.admin.campaign_form.campaign_size,
                        congratis_domain::MIN_CAMPAIGN_PARTICIPANTS,
                        congratis_domain::MAX_CAMPAIGN_PARTICIPANTS,
                        "количество участников",
                    ))
                }))
                .child(html!("div", {
                    .style("margin-top", "4px")
                    .child(html!("p", {
                        .class(styles::muted())
                        .text_signal(state.admin.campaign_form.campaign_size.signal().map(|count| {
                            format!("Так будет выглядеть ёлка: {count} шаров")
                        }))
                    }))
                    .child_signal(state.admin.campaign_form.campaign_size.signal().map(|count| {
                        Some(ornament_dots(count as usize))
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
                        .text_signal(state.admin.campaign_form.campaign_creating.signal().map(|creating| if creating { "Создаём…" } else { "Создать и получить ссылки" }))
                        .event(clone!(state, name_error => move |_: events::Click| {
                            if state.admin.campaign_form.campaign_creating.get() { return; }
                            name_error.set(None);
                            let name = state.admin.campaign_form.campaign_name.get_cloned();
                            if name.trim().is_empty() || name.chars().count() > 100 {
                                name_error.set(Some("Введите название: от 1 до 100 символов".into()));
                                return;
                            }
                            let count = state.admin.campaign_form.campaign_size.get();
                            state.admin.campaign_form.campaign_creating.set(true);
                            let csrf = state.csrf();
                            run(&state, move |current| async move {
                                let result = admin_api::create_campaign(&name, count, &csrf).await;
                                current.admin.campaign_form.campaign_creating.set(false);
                                let created = result?;
                                let links = created.invitations.into_iter().map(|invitation| InvitationLink {
                                    ornament_number: invitation.ornament_number,
                                    url: invite_url(&invitation.token),
                                }).collect();
                                current.admin.invite_urls.set(links);
                                open_dialog("admin-links-dialog");
                                current.admin.campaign_form.campaign_name.set(String::new());
                                load_campaigns(current.clone()).await;
                                close_dialog(&current, "admin-create-campaign-dialog");
                                Ok(Some(format!("Кампания «{}» создана. Сохраните одноразовые ссылки.", created.campaign.name)))
                            });
                        }))
                    }))
                }))
            })))
    })
}

pub(crate) fn delete_campaign_dialog(state: &AppState, campaign: &CampaignAdminItem) -> Dom {
    let state = state.clone();
    let campaign_id = campaign.id.clone();
    let campaign_name = campaign.name.clone();
    let invitation_count = campaign.participant_count;
    let submitted_count = campaign.submitted_count;
    let dialog_id = format!("delete-campaign-{campaign_id}");
    let title_id = format!("{dialog_id}-title");
    let confirmation = Mutable::new(String::new());
    let confirmation_error = Mutable::new(None::<String>);
    html!("div", {
        .child(html!("button", {
            .class(styles::adm_item_button())
            .attr("type", "button")
            .text("Удалить кампанию…")
            .event(clone!(state, dialog_id => move |event: events::Click| { remember_dialog_trigger(&state, &event); open_dialog(dialog_id.clone()); }))
        }))
        .child(crate::views::components::modal(
            crate::views::components::ModalCfg {
                id: &dialog_id,
                title_id: &title_id,
                close_label: Some("Закрыть удаление кампании"),
                on_close: Some(Box::new(clone!(state, dialog_id => move || {
                    close_dialog(&state, &dialog_id);
                }))),
                block_escape: false,
            },
            |close_button| html!("section", {
                .class(styles::adm_dialog_box())
                .children(close_button)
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
                    .child(html!("li", {
                        .text_signal(state.admin.campaign_participants.signal_ref(move |remote| {
                            let count = remote.data().map(|items| CampaignStats::from(items.as_slice()).greetings).unwrap_or(submitted_count);
                            format!("{count} поздравлений")
                        }))
                    }))
                    .child(html!("li", {
                        .text_signal(state.admin.campaign_participants.signal_ref(|remote| {
                            let count = remote.data().map(|items| CampaignStats::from(items.as_slice()).photos).unwrap_or_default();
                            format!("{count} фотографий (файлы тоже удаляются)")
                        }))
                    }))
                    .child(html!("li", {
                        .text_signal(state.admin.campaign_participants.signal_ref(|remote| {
                            let count = remote.data().map(|items| CampaignStats::from(items.as_slice()).likes).unwrap_or_default();
                            format!("{count} лайков")
                        }))
                    }))
                    .child(html!("li", {.text(&format!("{invitation_count} приглашений: все ссылки перестанут работать"))}))
                }))
                .child(crate::views::components::admin_field(
                    "Введите название кампании для подтверждения",
                    &format!("{dialog_id}-confirmation"),
                    &confirmation,
                    &confirmation_error,
                    crate::views::components::FieldAttrs {
                        input_type: "text",
                        max_length: None,
                        autocomplete: Some("off"),
                    },
                ))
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
                            let deleted_id = campaign_id.clone();
                            let deleted_name = campaign_name.clone();
                            let dialog_id = dialog_id.clone();
                            run(&state, move |current| async move {
                                admin_api::delete_campaign(&deleted_id, &deleted_name, &csrf).await?;
                                if current.admin.selected_campaign.lock_ref().as_ref().is_some_and(|item| item.id == deleted_id) {
                                    current.admin.selected_campaign.set(None);
                                    current.admin.campaign_participants.set(crate::state::Remote::Loading);
                                }
                                load_campaigns(current.clone()).await;
                                close_dialog(&current, &dialog_id);
                                Ok(Some(format!("Кампания «{deleted_name}» удалена.")))
                            });
                        }))
                    }))
                }))
            })))
    })
}

fn campaign_card(state: AppState, campaign: CampaignAdminItem) -> Dom {
    let protected = campaign.id == congratis_domain::LEGACY_CAMPAIGN_ID;
    let campaign_id = campaign.id.clone();
    let campaign_for_manage = campaign.clone();
    let initial_online_count = campaign.online_count;
    let participant_count = campaign.participant_count;
    let submitted_count = campaign.submitted_count;
    let campaign_online_count = state
        .admin
        .presence
        .campaign_online
        .signal_map()
        .key_cloned(campaign.id.clone())
        .map(move |count| count.unwrap_or(initial_online_count))
        .dedupe();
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
            .child(html!("span", {
                .class(styles::adm_system_badge())
                .attr("data-phase", campaign.phase.as_str())
                .text(campaign.phase.label())
            }))
            .apply_if(protected, |b| b.child(html!("span", {.class(styles::adm_system_badge()).text("Системная")})))
        }))
        .child(html!("small", {
            .class(styles::adm_item_note())
            .text_signal(campaign_online_count.map(move |online| {
                format!("Участников: {participant_count} · Онлайн: {online} · Поздравлений: {submitted_count}")
            }))
        }))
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
            .event(clone!(state => move |event: events::Click| {
                remember_dialog_trigger(&state, &event);
                state.admin.campaign_participants.set(crate::state::Remote::Loading);
                state.admin.selected_campaign.set(Some(campaign_for_manage.clone()));
                state.admin.campaign_invite_count.set("5".into());
                state.admin.participant_filter.set(crate::state::ParticipantFilter::All);
                focus_campaign_heading();
                let current = state.clone();
                let campaign_id = campaign_for_manage.id.clone();
                spawn_local(async move { load_campaign_participants(current, &campaign_id).await; });
            }))
        }))
    })
}

fn focus_campaign_heading() {
    crate::browser::after_frames(1, || {
        crate::browser::focus_id("campaign-detail-title");
    });
}

pub(crate) fn campaigns_panel(state: AppState, search: Mutable<String>) -> Dom {
    let notice_hidden = Mutable::new(false);
    let notice_state = state.clone();
    html!("section", {
        .class(styles::adm_campaign_list())
        .child(html!("h2", {.class(styles::adm_list_title()).text("Кампании")}))
        .child_signal(state.admin.campaigns.signal_cloned().map(clone!(notice_hidden, notice_state => move |remote| {
            crate::views::admin::feedback::remote_notice(
                &remote,
                "Не удалось загрузить кампании",
                &notice_hidden,
                {
                    let state = notice_state.clone();
                    move || {
                        let current = state.clone();
                        spawn_local(async move { load_campaigns(current).await; });
                    }
                },
            )
        })))
        .child(html!("input", {
            .class(styles::adm_search_input())
            .attr("type", "search")
            .attr("placeholder", "Поиск кампании")
            .attr("aria-label", "Поиск кампании")
            .prop_signal("value", search.signal_cloned())
            .event(clone!(search => move |event: events::Input| {
                if let Some(input) = event.target().and_then(|target| target.dyn_into::<HtmlInputElement>().ok()) {
                    search.set(input.value());
                }
            }))
        }))
        .child_signal(map_ref! {
            let remote = state.admin.campaigns.signal_cloned(),
            let query = search.signal_cloned() => (remote.clone(), query.clone())
        }.map(clone!(state => move |(remote, query)| {
            Some(match remote {
                crate::state::Remote::Loading => html!("p", {.class(styles::muted()).text("Загружаем кампании…")}),
                crate::state::Remote::Failed(_) => crate::views::admin::feedback::empty_state(
                    "Не удалось загрузить кампании",
                    "Повторите загрузку с помощью кнопки выше.",
                ),
                crate::state::Remote::Ready { data: items, .. } if items.is_empty() => html!("section", {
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
                crate::state::Remote::Ready { data: items, .. } => {
                    let filtered = filter_campaigns(&items, &query);
                    if filtered.is_empty() {
                        crate::views::admin::feedback::empty_state("Ничего не найдено", "Измени поисковый запрос или очисти поле поиска.")
                    } else {
                        let cards = filtered.into_iter().map(|campaign| campaign_card(state.clone(), campaign)).collect::<Vec<_>>();
                        html!("div", {.class(styles::adm_campaign_grid()).children(cards)})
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
