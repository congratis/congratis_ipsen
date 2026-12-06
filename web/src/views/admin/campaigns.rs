//! Админка: кампании.

use crate::api::admin as admin_api;
use crate::browser::invite_url;
use crate::data::load_campaigns;
use crate::dialog::{
    admin_dialog_signal, close_admin_dialog, open_admin_dialog, remember_dialog_trigger,
};
use crate::models::{campaign_stats_signal, CampaignItemState, CampaignStats, InvitationLink};
use crate::prelude::*;
use crate::state::{AppState, Remote};
use crate::styles;
use crate::util::run;
use crate::views::components::{admin_field, modal, FieldAttrs, ModalCfg};
use futures_signals::signal_map::SignalMapExt;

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
            .event(clone!(state => move |event: events::Click| { remember_dialog_trigger(&state, &event); open_admin_dialog(&state, "admin-create-campaign-dialog"); }))
        }))
        .child_signal(admin_dialog_signal(&state, "admin-create-campaign-dialog", clone!(state, name_error => move || modal(
            ModalCfg {
                id: "admin-create-campaign-dialog",
                title_id: "admin-create-campaign-title",
                close_label: Some("Закрыть создание кампании"),
                on_close: Some(Box::new(clone!(state => move || {
                    close_admin_dialog(&state, "admin-create-campaign-dialog");
                }))),
                on_removed: Some(Box::new(clone!(state => move || {
                    crate::dialog::restore_dialog_focus(&state);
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
                        .event(clone!(state => move |_: events::Click| close_admin_dialog(&state, "admin-create-campaign-dialog")))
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
                            let Some(session) = state.authenticated_session() else {
                                state.admin.campaign_form.campaign_creating.set(false);
                                return;
                            };
                            run(&state, move |current| async move {
                                let result = admin_api::create_campaign(&name, count, &csrf).await;
                                if !current.is_authenticated_session(&session) {
                                    if current
                                        .current_session()
                                        .is_some_and(|active| Rc::ptr_eq(&active, &session))
                                    {
                                        current.admin.campaign_form.campaign_creating.set(false);
                                    }
                                    return Ok(None);
                                }
                                current.admin.campaign_form.campaign_creating.set(false);
                                let created = result?;
                                let links = created.invitations.into_iter().map(|invitation| InvitationLink {
                                    ornament_number: invitation.ornament_number,
                                    url: invite_url(&invitation.token),
                                }).collect();
                                current.admin.invite_urls.set(links);
                                open_admin_dialog(&current, "admin-links-dialog");
                                current.admin.campaign_form.campaign_name.set(String::new());
                                let refresh_state = current.clone();
                                current.session_tasks.clone().spawn(async move {
                                    load_campaigns(refresh_state).await;
                                });
                                close_admin_dialog(&current, "admin-create-campaign-dialog");
                                Ok(Some(format!("Кампания «{}» создана. Сохраните одноразовые ссылки.", created.campaign.name)))
                            });
                        }))
                    }))
                }))
            })))))
    })
}

/// Подтверждение удаления: точное совпадение с текущим названием кампании.
fn deletion_confirmed(input: &str, campaign_name: &str) -> bool {
    input == campaign_name
}

/// Строки сводки в диалоге удаления. Фото и лайки известны только по загруженному списку участников:
/// в фазе голосования он не грузится, а до `Ready` пуст. Нули в этих случаях были бы ложью
/// в диалоге необратимого действия, поэтому там показывается нейтральный текст.
fn delete_summary_lines(
    stats: CampaignStats,
    participants_loaded: bool,
    voting: bool,
    submitted_count: usize,
) -> (String, String, String) {
    let known = participants_loaded && !voting;
    let greetings = if known {
        stats.greetings
    } else {
        submitted_count
    };
    let greetings = format!("{greetings} поздравлений");
    if known {
        (
            greetings,
            format!("{} фотографий (файлы тоже удаляются)", stats.photos),
            format!("{} лайков", stats.likes),
        )
    } else if participants_loaded {
        (
            greetings,
            "фотографии удаляются вместе с файлами".into(),
            "все лайки будут удалены".into(),
        )
    } else {
        (
            greetings,
            "фотографии: загружаются…".into(),
            "лайки: загружаются…".into(),
        )
    }
}

pub(crate) fn delete_campaign_dialog(state: &AppState, campaign: &CampaignItemState) -> Dom {
    // Одна сводка на все три строки; сам диалог собирается при открытии.
    let summary = map_ref! {
        let stats = campaign_stats_signal(&state.admin.campaign_participants),
        let status = state.admin.campaign_participants_status.signal_cloned(),
        let phase = campaign.phase.signal(),
        let submitted = campaign.submitted_count.signal() =>
            delete_summary_lines(
                *stats,
                matches!(status, Remote::Ready { .. }),
                *phase == congratis_api_types::campaigns::CampaignPhase::Voting,
                *submitted,
            )
    }
    .broadcast();
    let state = state.clone();
    let campaign_id = campaign.id.clone();
    let campaign = campaign.clone();
    let dialog_id = format!("delete-campaign-{campaign_id}");
    let title_id = format!("{dialog_id}-title");
    let confirmation = Mutable::new(String::new());
    let confirmation_error = Mutable::new(None::<String>);
    html!("div", {
        .child(html!("button", {
            .class(styles::adm_item_button())
            .attr("type", "button")
            .text("Удалить кампанию…")
            .event(clone!(state, dialog_id => move |event: events::Click| { remember_dialog_trigger(&state, &event); open_admin_dialog(&state, dialog_id.clone()); }))
        }))
        .child_signal(admin_dialog_signal(&state, dialog_id.clone(), clone!(state, dialog_id, title_id, campaign, confirmation, confirmation_error, campaign_id, summary => move || {
            crate::views::components::modal(
            crate::views::components::ModalCfg {
                id: &dialog_id,
                title_id: &title_id,
                close_label: Some("Закрыть удаление кампании"),
                on_close: Some(Box::new(clone!(state, dialog_id => move || {
                    close_admin_dialog(&state, &dialog_id);
                }))),
                on_removed: Some(Box::new(clone!(state => move || {
                    crate::dialog::restore_dialog_focus(&state);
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
                    .text_signal(campaign.name.signal_cloned().map(|name| format!("«{name}» будет удалена безвозвратно.")))
                }))
                .child(html!("ul", {
                    .style("margin", "0")
                    .style("padding-left", "20px")
                    .style("display", "flex")
                    .style("flex-direction", "column")
                    .style("gap", "6px")
                    .style("text-align", "left")
                    .child(html!("li", {
                        .text_signal(summary.signal_ref(|lines| lines.0.clone()))
                    }))
                    .child(html!("li", {
                        .text_signal(summary.signal_ref(|lines| lines.1.clone()))
                    }))
                    .child(html!("li", {
                        .text_signal(summary.signal_ref(|lines| lines.2.clone()))
                    }))
                    .child(html!("li", {
                        .text_signal(campaign.participant_count.signal().map(
                            |count| format!("{count} приглашений: все ссылки перестанут работать"),
                        ))
                    }))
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
                        .event(clone!(state, dialog_id => move |_: events::Click| close_admin_dialog(&state, &dialog_id)))
                    }))
                    .child(html!("button", {
                        .class(styles::adm_danger_button())
                        .attr("type", "button")
                        .text("Удалить навсегда")
                        .event(clone!(state, dialog_id, campaign_id, campaign, confirmation, confirmation_error => move |_: events::Click| {
                            // Имя читается один раз: им же подтверждается удаление на сервере и формируется сообщение.
                            let campaign_name = campaign.name.get_cloned();
                            if !deletion_confirmed(&confirmation.get_cloned(), &campaign_name) {
                                confirmation_error.set(Some("Название кампании не совпадает".into()));
                                return;
                            }
                            confirmation_error.set(None);
                            let csrf = state.csrf();
                            let Some(session) = state.authenticated_session() else {
                                return;
                            };
                            let deleted_id = campaign_id.clone();
                            let deleted_name = campaign_name.clone();
                            let dialog_id = dialog_id.clone();
                            run(&state, move |current| async move {
                                let result = admin_api::delete_campaign(&deleted_id, &deleted_name, &csrf).await;
                                if !current.is_authenticated_session(&session) {
                                    return Ok(None);
                                }
                                result?;
                                if current.admin.selected_id.get_cloned().as_deref() == Some(deleted_id.as_str()) {
                                    current.admin.select(None);
                                }
                                let refresh_state = current.clone();
                                current.session_tasks.clone().spawn(async move {
                                    load_campaigns(refresh_state).await;
                                });
                                close_admin_dialog(&current, &dialog_id);
                                Ok(Some(format!("Кампания «{deleted_name}» удалена.")))
                            });
                        }))
                    }))
                }))
            }))})))
    })
}

fn campaign_card(state: AppState, campaign: CampaignItemState) -> Dom {
    let protected = campaign.id == congratis_domain::LEGACY_CAMPAIGN_ID;
    let campaign_id = campaign.id.clone();
    let campaign_for_manage = campaign.clone();
    let campaign_online_count = state
        .admin
        .presence
        .campaign_online
        .signal_map_cloned()
        .key_cloned(campaign.id.clone())
        .map(|count| count.unwrap_or(0));
    let summary = map_ref! {
        let online = campaign_online_count,
        let participants = campaign.participant_count.signal(),
        let submitted = campaign.submitted_count.signal() =>
            format!("Участников: {participants} · Онлайн: {online} · Поздравлений: {submitted}")
    };
    let progress = map_ref! {
        let submitted = campaign.submitted_count.signal(),
        let participants = campaign.participant_count.signal() =>
            submitted.saturating_mul(100).checked_div(*participants).unwrap_or(0).min(100)
    };
    let progress_width = map_ref! {
        let submitted = campaign.submitted_count.signal(),
        let participants = campaign.participant_count.signal() =>
            format!("{}%", submitted.saturating_mul(100).checked_div(*participants).unwrap_or(0).min(100))
    };
    html!("article", {
        .class(styles::adm_item())
        .class_signal(styles::adm_item_selected(), state.admin.selected_id.signal_ref(move |selected| selected.as_deref() == Some(campaign_id.as_str())))
        .attr("data-testid", "admin-item")
        .child(html!("div", {
            .style("display", "flex")
            .style("align-items", "center")
            .style("justify-content", "space-between")
            .style("gap", "8px")
            .child(html!("strong", {
                .class(styles::adm_item_name())
                .text_signal(campaign.name.signal_cloned())
            }))
            .child(html!("span", {
                .class(styles::adm_system_badge())
                .attr_signal("data-phase", campaign.phase.signal().map(|phase| phase.as_str()))
                .text_signal(campaign.phase.signal().map(|phase| phase.label()))
            }))
            .apply_if(protected, |b| b.child(html!("span", {.class(styles::adm_system_badge()).text("Системная")})))
        }))
        .child(html!("small", {
            .class(styles::adm_item_note())
            .text_signal(summary)
        }))
        .child(html!("div", {
            .class(styles::adm_progress_track())
            .attr("role", "progressbar")
            .attr("aria-label", "Заполнение кампании")
            .attr("aria-valuemin", "0")
            .attr("aria-valuemax", "100")
            .child(html!("span", {
                .class(styles::adm_progress_fill())
                .style_signal("width", progress_width)
            }))
        }))
        .child(html!("small", {
            .class(styles::adm_item_note())
            .text_signal(progress.map(|value| format!("Заполнено {value}%")))
        }))
        .child(html!("small", {.class(styles::adm_item_note()).text(if protected { "Системная кампания — удаление запрещено" } else { "Кампания доступна для управления" })}))
        .child(html!("button", {
            .class(styles::adm_item_button())
            .text("Участники и приглашения")
            .event(clone!(state => move |event: events::Click| {
                remember_dialog_trigger(&state, &event);
                state.admin.select(Some(campaign_for_manage.id.clone()));
                state.admin.campaign_invite_count.set("5".into());
                state.admin.participant_filter.set(crate::state::ParticipantFilter::All);
            }))
        }))
    })
}

pub(crate) fn campaigns_panel(state: AppState, search: Mutable<String>) -> Dom {
    let empty_state = state.clone();
    let notice_hidden = Mutable::new(false);
    let notice_state = state.clone();
    let query_for_rows = search.clone();
    html!("section", {
        .class(styles::adm_campaign_list())
        .child(html!("h2", {.class(styles::adm_list_title()).text("Кампании")}))
        .child_signal(state.admin.campaigns_status.signal_cloned().map(clone!(notice_hidden, notice_state => move |remote| {
            crate::views::admin::feedback::remote_notice(
                &remote,
                "Не удалось загрузить кампании",
                &notice_hidden,
                {
                    let state = notice_state.clone();
                    move || {
                        let current = state.clone();
                        state.session_tasks.clone().spawn(async move { load_campaigns(current).await; });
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
            let remote = state.admin.campaigns_status.signal_cloned(),
            let campaigns = state.admin.campaigns.signal_vec_cloned().to_signal_cloned() => {
                match remote {
                    crate::state::Remote::Loading if campaigns.is_empty() =>
                        Some(html!("p", {.class(styles::muted()).text("Загружаем кампании…")})),
                    crate::state::Remote::Failed(_) if campaigns.is_empty() =>
                        Some(crate::views::admin::feedback::empty_state(
                            "Не удалось загрузить кампании",
                            "Повторите загрузку с помощью кнопки выше.",
                        )),
                    crate::state::Remote::Ready { .. } if campaigns.is_empty() =>
                        Some(html!("section", {
                            .class(styles::adm_empty_state())
                            .child(html!("strong", {.text("Пока нет кампаний")}))
                            .child(html!("p", {.text("Создай новую кампанию, чтобы выпустить персональные приглашения.")}))
                            .child(html!("button", {
                                .class(styles::primary())
                                .attr("type", "button")
                                .text("Создать первую кампанию")
                                .event(clone!(empty_state => move |event: events::Click| {
                                    remember_dialog_trigger(&empty_state, &event);
                                    open_admin_dialog(&empty_state, "admin-create-campaign-dialog");
                                }))
                            }))
                        })),
                    _ => None,
                }
            }
        })
        .child(html!("div", {
            .class(styles::adm_campaign_grid())
            .children_signal_vec(
                state.admin.campaigns.signal_vec_cloned()
                    .filter_signal_cloned(clone!(query_for_rows => move |campaign| {
                        let name = campaign.name.clone();
                        query_for_rows.signal_cloned().map(move |query| {
                            let query = query.trim().to_lowercase();
                            query.is_empty() || name.get_cloned().to_lowercase().contains(&query)
                        })
                    }))
                    .map(clone!(state => move |campaign| campaign_card(state.clone(), campaign)))
            )
        }))
    })
}

#[cfg(test)]
mod delete_confirmation_tests {
    use super::deletion_confirmed;

    #[test]
    fn confirmation_requires_exact_current_name() {
        assert!(deletion_confirmed("Отдел", "Отдел"));
        assert!(!deletion_confirmed("отдел", "Отдел"));
        assert!(!deletion_confirmed("Отдел ", "Отдел"));
        assert!(!deletion_confirmed("Старое имя", "Новое имя"));
    }
}

#[cfg(test)]
mod delete_summary_tests {
    use super::delete_summary_lines;
    use crate::models::CampaignStats;

    fn stats() -> CampaignStats {
        CampaignStats {
            greetings: 3,
            photos: 2,
            likes: 7,
            activated: 4,
        }
    }

    #[test]
    fn loaded_writing_phase_shows_exact_numbers() {
        let (g, p, l) = delete_summary_lines(stats(), true, false, 9);
        assert_eq!(g, "3 поздравлений");
        assert!(p.starts_with("2 фотографий"));
        assert_eq!(l, "7 лайков");
    }

    #[test]
    fn voting_phase_never_shows_zero_photos_or_likes() {
        let (g, p, l) = delete_summary_lines(CampaignStats::default(), true, true, 5);
        assert_eq!(g, "5 поздравлений");
        assert!(!p.starts_with('0'));
        assert!(!l.starts_with('0'));
    }

    #[test]
    fn loading_state_is_not_reported_as_zero() {
        let (g, p, l) = delete_summary_lines(CampaignStats::default(), false, false, 4);
        assert_eq!(g, "4 поздравлений");
        assert!(p.contains("загружаются"));
        assert!(l.contains("загружаются"));
    }
}
