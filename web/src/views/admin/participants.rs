//! Админка: участники кампании.

use crate::api::{post_empty, post_json};
use crate::data::{load_campaign_participants, load_campaigns};
use crate::dialog::{open_dialog, remember_dialog_trigger};
use crate::models::{CampaignAdminItem, CreatedInvitation, InvitationLink, Participant};
use crate::prelude::*;
use crate::state::{AppState, ParticipantFilter};
use crate::styles;
use crate::util::set_note;
use crate::views::admin::campaigns::delete_campaign_dialog;
use crate::views::admin::detail::campaign_detail;
use crate::views::components::avatar_dom;

pub(crate) fn campaign_participants_panel(state: AppState) -> Dom {
    let active_tab = Mutable::new("participants".to_owned());
    html!("section", {
        .class(styles::adm_invite_list())
        .child_signal(state.admin.selected_campaign.signal_cloned().map(clone!(state, active_tab => move |selected| {
            selected.map(|campaign| {
                let campaign_id = campaign.id.clone();
                let campaign_for_tabs = campaign.clone();
                html!("div", {
                    .child(campaign_detail(&state, &campaign))
                    .child_signal(map_ref! {
                        let participants = state.admin.campaign_participants.signal_cloned(),
            let error = state.admin.participants_error.signal_cloned(),
            let hidden = state.admin.participants_error_hidden.signal() => (participants.clone(), error.clone(), *hidden)
        }.map(clone!(state, campaign_id => move |(participants, error, hidden)| {
                        if participants.is_some() {
                            error.map(|error| {
                                let retry_state = state.clone();
                                let retry_id = campaign_id.clone();
                                let hide_state = state.clone();
                                crate::views::admin::feedback::stale_data_notice(
                                    "Не удалось обновить участников",
                                    error,
                                    hidden,
                                    move || {
                                let current = retry_state.clone();
                                let id = retry_id.clone();
                                spawn_local(async move { load_campaign_participants(current, &id).await; });
                            },
                                    move || hide_state.admin.participants_error_hidden.set(true),
                                )
                            })
                        } else {
                            None
                        }
                    })))
                    .child(tab_bar(&active_tab))
                    .child_signal(active_tab.signal_cloned().map(clone!(state, campaign_id, campaign_for_tabs => move |tab| {
                        Some(html!("div", {
                            .attr("id", "campaign-tabpanel")
                            .attr("role", "tabpanel")
                            .attr("tabindex", "0")
                            .attr("aria-labelledby", &format!("campaign-tab-{tab}"))
                            .child(match tab.as_str() {
                                "participants" => participants_tab(&state, &campaign_id),
                                "invitations" => invitations_tab(&state, &campaign_id),
                                "leaderboard" => leaderboard_tab(&state),
                                _ => settings_tab(&state, &campaign_for_tabs),
                            })
                        }))
                    })))
                })
            })
        })))
    })
}

fn participants_tab(state: &AppState, campaign_id: &str) -> Dom {
    let state = state.clone();
    let campaign_id = campaign_id.to_owned();
    html!("div", {
        .child_signal(map_ref! {
            let participants = state.admin.campaign_participants.signal_cloned(),
            let error = state.admin.participants_error.signal_cloned(),
            let hidden = state.admin.participants_error_hidden.signal() => (participants.clone(), error.clone(), *hidden)
        }.map(clone!(state, campaign_id => move |(participants, error, hidden)| {
            Some(match participants {
                None => {
                    if let Some(error) = error.as_ref() {
                        let error = error.clone();
                        let retry_state = state.clone();
                        let retry_id = campaign_id.clone();
                        let hide_state = state.clone();
                        crate::views::admin::feedback::load_error(
                            "Не удалось загрузить участников",
                            error,
                            hidden,
                            move || {
                                let current = retry_state.clone();
                                let id = retry_id.clone();
                                spawn_local(async move { load_campaign_participants(current, &id).await; });
                            },
                            move || hide_state.admin.participants_error_hidden.set(true),
                        )
                    } else {
                        html!("p", {.class(styles::muted()).text("Загружаем участников…")})
                    }
                },
                Some(items) if items.is_empty() => crate::views::admin::feedback::empty_state("Участников пока нет", "После активации приглашений участники появятся здесь."),
                Some(items) => {
                    let refresh_campaign_id = campaign_id.clone();
                    let refresh: Rc<dyn Fn(AppState)> = Rc::new(move |current| {
                        let campaign_id = refresh_campaign_id.clone();
                        spawn_local(async move {
                            load_campaign_participants(current.clone(), &campaign_id).await;
                            load_campaigns(current).await;
                        });
                    });
                    participants_table(state.clone(), items, format!("/api/admin/campaigns/{campaign_id}/invitations"), refresh, true)
                },
            })
        })))
    })
}

fn invitations_tab(state: &AppState, campaign_id: &str) -> Dom {
    let state = state.clone();
    let campaign_id = campaign_id.to_owned();
    html!("section", {
        .class(styles::adm_invitation_tools())
        .child(html!("label", {
            .class(styles::adm_list_label())
            .text("Количество новых приглашений (1–35)")
            .child(html!("input", {
                .class(styles::adm_list_input())
                .attr("type", "number").attr("min", "1").attr("max", "35").attr("step", "1")
                .attr("aria-label", "Количество новых приглашений")
                .prop("value", &state.admin.campaign_invite_count.get_cloned())
                .event(clone!(state => move |event: events::Input| {
                    if let Some(input) = event.target().and_then(|target| target.dyn_into::<HtmlInputElement>().ok()) {
                        state.admin.campaign_invite_count.set(input.value());
                    }
                }))
            }))
        }))
        .child(html!("button", {
            .class(styles::primary())
            .text("Добавить приглашения")
            .event(clone!(state, campaign_id => move |event: events::Click| {
                remember_dialog_trigger(&state, &event);
                let count = match state.admin.campaign_invite_count.get_cloned().parse::<i16>() {
                    Ok(value) if (1..=35).contains(&value) => value,
                    _ => { set_note(&state, "Количество новых приглашений должно быть от 1 до 35"); return; }
                };
                let csrf = state.csrf();
                let current = state.clone();
                let path = format!("/api/admin/campaigns/{campaign_id}/invitations");
                let refresh_campaign_id = campaign_id.clone();
                spawn_local(async move {
                    let body = serde_json::json!({ "count": count });
                    match post_json::<Vec<CreatedInvitation>>(&path, &body, Some(&csrf)).await {
                        Ok(created) => {
                            let origin = web_sys::window().map(|window| window.location().origin().unwrap_or_default()).unwrap_or_default();
                            let links = created.into_iter().map(|invitation| InvitationLink {
                                ornament_number: invitation.ornament_number,
                                url: format!("{origin}/#invite={}", invitation.token),
                            }).collect();
                            current.admin.invite_urls.set(links);
                            open_dialog("admin-links-dialog");
                            set_note(&current, "Новые приглашения созданы. Сохраните одноразовые ссылки.");
                            load_campaign_participants(current.clone(), &refresh_campaign_id).await;
                            load_campaigns(current.clone()).await;
                        }
                        Err(error) => set_note(&current, error),
                    }
                });
            }))
        }))
        .child_signal(map_ref! {
            let participants = state.admin.campaign_participants.signal_cloned(),
            let error = state.admin.participants_error.signal_cloned(),
            let hidden = state.admin.participants_error_hidden.signal() => (participants.clone(), error.clone(), *hidden)
        }.map(clone!(state, campaign_id => move |(participants, error, hidden)| {
            Some(match participants {
                None => {
                    if let Some(error) = error.as_ref() {
                        let error = error.clone();
                        let retry_state = state.clone();
                        let retry_id = campaign_id.clone();
                        let hide_state = state.clone();
                        crate::views::admin::feedback::load_error(
                            "Не удалось загрузить приглашения",
                            error,
                            hidden,
                            move || {
                                let current = retry_state.clone();
                                let id = retry_id.clone();
                                spawn_local(async move { load_campaign_participants(current, &id).await; });
                            },
                            move || hide_state.admin.participants_error_hidden.set(true),
                        )
                    } else {
                        html!("p", {.class(styles::muted()).text("Загружаем приглашения…")})
                    }
                },
                Some(items) if items.is_empty() => crate::views::admin::feedback::empty_state("Приглашений пока нет", "Добавьте приглашения, чтобы выдать участникам личные ссылки."),
                Some(items) => {
                    let refresh_campaign_id = campaign_id.clone();
                    let refresh: Rc<dyn Fn(AppState)> = Rc::new(move |current| {
                        let campaign_id = refresh_campaign_id.clone();
                        spawn_local(async move {
                            load_campaign_participants(current.clone(), &campaign_id).await;
                            load_campaigns(current).await;
                        });
                    });
                    invitations_list(
                        &state,
                        items,
                        format!("/api/admin/campaigns/{campaign_id}/invitations"),
                        refresh,
                    )
                },
            })
        })))
    })
}

/// Отдельный список приглашений: статус, дата выдачи и действия по каждому шару.
fn invitations_list(
    state: &AppState,
    mut items: Vec<Participant>,
    invitation_base: String,
    refresh: Rc<dyn Fn(AppState)>,
) -> Dom {
    items.sort_by_key(|item| item.ornament_number);
    let total = items.len();
    html!("section", {
        .child(html!("p", {
            .class(styles::muted())
            .text("Ссылка показывается один раз. После выдачи её можно только перевыпустить.")
        }))
        .child(html!("div", {
            .style("display", "flex")
            .style("flex-direction", "column")
            .style("gap", "8px")
            .children(items.iter().map(|item| {
                invitation_row(state, item, &invitation_base, refresh.clone())
            }))
        }))
        .child(html!("p", {
            .class(styles::adm_table_foot())
            .text(&format!("Приглашений: {total}"))
        }))
    })
}

fn invitation_row(
    state: &AppState,
    participant: &Participant,
    invitation_base: &str,
    refresh: Rc<dyn Fn(AppState)>,
) -> Dom {
    let number = participant.ornament_number;
    let revoked = participant.revoked;
    let opened = participant.activated || participant.submitted;
    let (label, tone, action_status) = if revoked {
        ("Отозвана", "revoked", Status::Revoked)
    } else if opened {
        ("Открыта", "submitted", Status::Waiting)
    } else {
        ("Выдана", "waiting", Status::Waiting)
    };
    let issued = invitation_issued_date(participant.created_at);
    html!("article", {
        .style("display", "flex")
        .style("align-items", "center")
        .style("justify-content", "space-between")
        .style("gap", "12px")
        .style("padding", "12px")
        .style("border", "1px solid var(--line)")
        .style("border-radius", "12px")
        .style("background", "#071e19a8")
        .child(html!("div", {
            .style("display", "flex")
            .style("flex-direction", "column")
            .style("gap", "5px")
            .child(html!("div", {
                .style("display", "flex")
                .style("align-items", "center")
                .style("gap", "9px")
                .child(html!("strong", {.text(&format!("Шар №{number}"))}))
                .child(html!("span", {
                    .class(styles::adm_status(tone))
                    .text(label)
                }))
            }))
            .child(html!("small", {
                .class(styles::muted())
                .text(&issued)
            }))
        }))
        .child(actions_cell(
            state,
            action_status,
            number,
            invitation_base,
            refresh,
        ))
    })
}

/// Дата выдачи в коротком локализованном формате «выдана 24 ноя».
fn invitation_issued_date(timestamp: i64) -> String {
    let date = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(
        timestamp.saturating_mul(1000) as f64,
    ));
    let month = match date.get_month() {
        0 => "янв",
        1 => "фев",
        2 => "мар",
        3 => "апр",
        4 => "мая",
        5 => "июн",
        6 => "июл",
        7 => "авг",
        8 => "сен",
        9 => "окт",
        10 => "ноя",
        _ => "дек",
    };
    format!("выдана {} {month}", date.get_date())
}

fn leaderboard_tab(state: &AppState) -> Dom {
    let state = state.clone();
    html!("div", {
        .child_signal(map_ref! {
            let participants = state.admin.campaign_participants.signal_cloned(),
            let error = state.admin.participants_error.signal_cloned(),
            let hidden = state.admin.participants_error_hidden.signal() => (participants.clone(), error.clone(), *hidden)
        }.map(clone!(state => move |(participants, error, hidden)| {
            Some(match participants {
                None => {
                    if let Some(error) = error.as_ref() {
                        let error = error.clone();
                        let retry_state = state.clone();
                        let retry_id = state.admin.selected_campaign.get_cloned().map(|campaign| campaign.id).unwrap_or_default();
                        let hide_state = state.clone();
                        crate::views::admin::feedback::load_error(
                            "Не удалось загрузить рейтинг",
                            error,
                            hidden,
                            move || {
                                let current = retry_state.clone();
                                let id = retry_id.clone();
                                spawn_local(async move { load_campaign_participants(current, &id).await; });
                            },
                            move || hide_state.admin.participants_error_hidden.set(true),
                        )
                    } else {
                        html!("p", {.class(styles::muted()).text("Загружаем рейтинг…")})
                    }
                },
                Some(mut items) => {
                    items.sort_by(|a, b| b.like_count.cmp(&a.like_count).then_with(|| a.ornament_number.cmp(&b.ornament_number)));
                    let ranked = items.into_iter().filter(|item| item.submitted && item.like_count > 0).collect::<Vec<_>>();
                    if ranked.is_empty() {
                        crate::views::admin::feedback::empty_state("Рейтинг пока пуст", "Лайки появятся здесь после первых голосов за поздравления.")
                    } else {
                        html!("div", {
                            .class(styles::adm_leaderboard())
                            .children(ranked.into_iter().enumerate().map(|(index, participant)| {
                                let name = participant.display_name.unwrap_or_else(|| format!("Шар №{}", participant.ornament_number));
                                let avatar = participant.avatar_filename.map(|filename| format!("/avatars/{filename}"));
                                html!("article", {
                                    .class(styles::adm_leaderboard_row())
                                    .child(html!("span", {.class(styles::adm_leaderboard_rank()).text(&(index + 1).to_string())}))
                                    .child(crate::views::components::avatar_dom(
                                        participant.surname.as_deref().unwrap_or(""),
                                        participant.first_name.as_deref().unwrap_or(""),
                                        avatar,
                                    ))
                                    .child(html!("strong", {.style("flex", "1").text(&name)}))
                                    .child(html!("b", {.class(styles::adm_like_count()).text(&format!("♥ {}", participant.like_count))}))
                                })
                            }))
                        })
                    }
                }
            })
        })))
    })
}

fn settings_tab(state: &AppState, campaign: &CampaignAdminItem) -> Dom {
    let protected = campaign.id == "legacy-default";
    html!("div", {
        .child(html!("section", {
            .class(styles::adm_settings())
            .child(html!("label", {
                .class(styles::adm_list_label())
                .text("Название кампании")
                .child(html!("input", {
                    .class(styles::adm_list_input())
                    .attr("type", "text")
                    .attr("disabled", "")
                    .attr("title", "Переименование кампании пока не поддерживается серверным API.")
                    .prop("value", &campaign.name)
                }))
            }))
            .child(html!("button", {
                .class(styles::adm_unavailable_button())
                .style("margin-top", "10px")
                .attr("type", "button")
                .attr("disabled", "")
                .attr("title", "Переименование кампании пока не поддерживается серверным API.")
                .text("Сохранить название")
            }))
            .child(html!("h3", {.class(styles::adm_settings_title()).text("Экспорт")}))
            .child(html!("div", {
                .class(styles::adm_links_actions())
                .child(html!("button", {
                    .class(styles::adm_unavailable_button())
                    .attr("type", "button")
                    .attr("disabled", "")
                    .attr("title", "Администратор пока не может читать поздравления именованной кампании: нужен отдельный API.")
                    .text("Поздравления CSV")
                }))
                .child(html!("button", {
                    .class(styles::adm_unavailable_button())
                    .attr("type", "button")
                    .attr("disabled", "")
                    .attr("title", "Одноразовые токены после выпуска не восстанавливаются: сервер хранит только их хеши.")
                    .text("Ссылки CSV")
                }))
            }))
        }))
        .child(danger_zone(state, campaign, protected))
    })
}

/// Удаление кампании: единственное место, откуда оно запускается.
fn danger_zone(state: &AppState, campaign: &CampaignAdminItem, protected: bool) -> Dom {
    html!("section", {
        .class(styles::adm_danger_zone())
        .child(html!("h3", {.class(styles::adm_settings_title()).text("Опасная зона")}))
        .child(html!("p", {
            .class(styles::muted())
            .text(if protected {
                "Системную кампанию удалить нельзя."
            } else {
                "Удалить кампанию вместе с поздравлениями и фото. Действие необратимо."
            })
        }))
        .apply_if(!protected, |b| b.child(delete_campaign_dialog(state, campaign)))
    })
}

fn tab_bar(active: &Mutable<String>) -> Dom {
    html!("nav", {
        .class(styles::adm_tabs())
        .attr("role", "tablist")
        .attr("aria-label", "Разделы кампании")
        .child(tab_button("Участники", "participants", active))
        .child(tab_button("Приглашения", "invitations", active))
        .child(tab_button("Лидерборд", "leaderboard", active))
        .child(tab_button("Настройки", "settings", active))
    })
}

fn tab_button(label: &'static str, id: &'static str, active: &Mutable<String>) -> Dom {
    html!("button", {
        .class(styles::adm_tab())
        .attr("type", "button")
        .attr("role", "tab")
        .attr("id", &format!("campaign-tab-{id}"))
        .attr("aria-controls", "campaign-tabpanel")
        .attr_signal("aria-selected", active.signal_cloned().map(move |selected| if selected == id { "true" } else { "false" }))
        .attr_signal("tabindex", active.signal_cloned().map(move |selected| if selected == id { "0" } else { "-1" }))
        .style_signal("color", active.signal_cloned().map(move |selected| if selected == id { "var(--cream)" } else { "var(--muted)" }))
        .style_signal("border-bottom-color", active.signal_cloned().map(move |selected| if selected == id { "var(--gold)" } else { "transparent" }))
        .text(label)
        .event(clone!(active => move |_: events::Click| active.set(id.to_owned())))
        .event(clone!(active => move |event: events::KeyDown| {
            let next = match (id, event.key().as_str()) {
                ("participants", "ArrowRight") => "invitations",
                ("invitations", "ArrowRight") => "leaderboard",
                ("leaderboard", "ArrowRight") => "settings",
                ("settings", "ArrowRight") => "participants",
                ("participants", "ArrowLeft") => "settings",
                ("settings", "ArrowLeft") => "leaderboard",
                ("leaderboard", "ArrowLeft") => "invitations",
                ("invitations", "ArrowLeft") => "participants",
                (_, "Home") => "participants",
                (_, "End") => "settings",
                _ => return,
            };
            event.prevent_default();
            active.set(next.to_owned());
            if let Some(element) = web_sys::window()
                .and_then(|window| window.document())
                .and_then(|document| document.get_element_by_id(&format!("campaign-tab-{next}")))
                .and_then(|element| element.dyn_into::<HtmlElement>().ok())
            {
                let _ = element.focus();
            }
        }))
    })
}

const FILTERS: [(ParticipantFilter, &str); 5] = [
    (ParticipantFilter::All, "Все"),
    (ParticipantFilter::Submitted, "Отправили"),
    (ParticipantFilter::Filling, "Пишут"),
    (ParticipantFilter::Waiting, "Ждут"),
    (ParticipantFilter::Revoked, "Отозваны"),
];

/// Попадает ли участник в выбранную группу (по единому статусу, см. `status`).
pub(crate) fn filter_matches(filter: ParticipantFilter, participant: &Participant) -> bool {
    let status = status(participant);
    match filter {
        ParticipantFilter::All => true,
        ParticipantFilter::Submitted => status == Status::Submitted,
        ParticipantFilter::Filling => status == Status::Filling,
        ParticipantFilter::Waiting => {
            matches!(status, Status::Online | Status::Activated | Status::Waiting)
        }
        ParticipantFilter::Revoked => status == Status::Revoked,
    }
}

fn count_matching(items: &[Participant], filter: ParticipantFilter) -> usize {
    items
        .iter()
        .filter(|item| filter_matches(filter, item))
        .count()
}

fn filter_bar(filter: &Mutable<ParticipantFilter>, items: &[Participant]) -> Dom {
    html!("div", {
        .class(styles::adm_filters())
        .attr("role", "group")
        .attr("aria-label", "Фильтр участников")
        .children(FILTERS.iter().map(|(value, label)| {
            let value = *value;
            let count = count_matching(items, value);
            html!("button", {
                .class(styles::adm_chip())
                .class_signal(styles::adm_chip_active(), filter.signal().map(move |active| active == value))
                .attr("type", "button")
                .attr_signal("aria-pressed", filter.signal().map(move |active| if active == value { "true" } else { "false" }))
                .text(&format!("{label} {count}"))
                .event(clone!(filter => move |_: events::Click| filter.set(value)))
            })
        }))
    })
}

/// Пустое состояние до первого поздравления с действующей кнопкой напоминания.
fn no_greetings_reminder(state: &AppState) -> Dom {
    let state = state.clone();
    let campaign_name = state
        .admin
        .selected_campaign
        .lock_ref()
        .as_ref()
        .map(|campaign| campaign.name.clone())
        .unwrap_or_else(|| "нашей ёлке".to_owned());
    let reminder = format!(
        "Привет! Приглашаем тебя оставить поздравление в кампании «{campaign_name}». Открой личную ссылку и добавь своё пожелание. Будем рады твоему участию!"
    );
    html!("section", {
        .class(styles::adm_empty_state())
        .child(html!("strong", {.text("Пока никто не отправил поздравление")}))
        .child(html!("p", {.text("Отправь участникам короткое напоминание о личных приглашениях.")}))
        .child(html!("button", {
            .class(styles::adm_header_button())
            .attr("type", "button")
            .text("Копировать текст напоминания")
            .event(clone!(state, reminder => move |_: events::Click| {
                let current = state.clone();
                if let Some(window) = web_sys::window() {
                    let promise = window.navigator().clipboard().write_text(&reminder);
                    spawn_local(async move {
                        match JsFuture::from(promise).await {
                            Ok(_) => set_note(&current, "Текст напоминания скопирован."),
                            Err(_) => set_note(&current, "Не удалось скопировать текст. Проверьте разрешение браузера на буфер обмена."),
                        }
                    });
                } else {
                    set_note(&current, "Буфер обмена недоступен в этом браузере.");
                }
            }))
        }))
    })
}

/// Таблица участников: №, участник, статус, лайки, действия. Фильтры по группам
/// включаются `show_filters`; выбранная группа хранится в `AdminState`.
pub(crate) fn participants_table(
    state: AppState,
    participants: Vec<Participant>,
    invitation_base: String,
    refresh: Rc<dyn Fn(AppState)>,
    show_filters: bool,
) -> Dom {
    let total = participants.len();
    let filter = state.admin.participant_filter.clone();
    let participants = Rc::new(participants);
    html!("section", {
        .apply_if(show_filters && participants.iter().all(|item| !item.submitted), |b| b.child(no_greetings_reminder(&state)))
        .apply_if(show_filters, |b| b.child(filter_bar(&filter, &participants)))
        .child_signal(filter.signal().map(clone!(state, participants, invitation_base, refresh => move |active| {
            let active = if show_filters { active } else { ParticipantFilter::All };
            let rows = participants
                .iter()
                .filter(|item| filter_matches(active, item))
                .collect::<Vec<_>>();
            let shown = rows.len();
            Some(html!("div", {
                .child(html!("div", {
                    .class(styles::adm_table_wrap())
                    .child(html!("table", {
                        .class(styles::adm_table())
                        .attr("aria-label", "Участники кампании")
                        .child(table_head())
                        .child(html!("tbody", {
                            .class(styles::adm_tbody())
                            .apply_if(rows.is_empty(), |b| b.child(html!("tr", {
                                .child(html!("td", {
                                    .class(styles::adm_td())
                                    .class(styles::muted())
                                    .attr("colspan", "5")
                                    .text("В этой группе пока никого нет")
                                }))
                            })))
                            .children(rows.into_iter().map(|participant| {
                                participant_row(&state, participant, &invitation_base, refresh.clone())
                            }))
                        }))
                    }))
                }))
                .child(html!("p", {
                    .class(styles::adm_table_foot())
                    .text(&format!(
                        "Показано {shown} из {total} · ссылки можно скопировать только сразу после выдачи, дальше доступно лишь перевыпустить"
                    ))
                }))
            }))
        })))
    })
}

fn table_head() -> Dom {
    html!("thead", {
        .class(styles::adm_thead())
        .child(html!("tr", {
            .children([
                html!("th", {.class(styles::adm_th()).attr("scope", "col").text("№")}),
                html!("th", {.class(styles::adm_th()).attr("scope", "col").text("Участник")}),
                html!("th", {.class(styles::adm_th()).attr("scope", "col").text("Статус")}),
                html!("th", {.class(styles::adm_th()).attr("scope", "col").text("Лайки")}),
                html!("th", {.class(styles::adm_th()).attr("scope", "col").child(html!("span", {.class(styles::adm_sr_only()).text("Действия")}))}),
            ])
        }))
    })
}

fn participant_row(
    state: &AppState,
    participant: &Participant,
    invitation_base: &str,
    refresh: Rc<dyn Fn(AppState)>,
) -> Dom {
    let number = participant.ornament_number;
    let participant_status = status(participant);
    let name = participant
        .display_name
        .clone()
        .filter(|name| !name.trim().is_empty());
    let named = participant.surname.is_some() || participant.first_name.is_some();
    let avatar = participant
        .avatar_filename
        .as_ref()
        .map(|filename| format!("/avatars/{filename}"));
    let surname = participant.surname.clone().unwrap_or_default();
    let first_name = participant.first_name.clone().unwrap_or_default();
    let likes = if participant.submitted {
        participant.like_count.to_string()
    } else {
        "—".to_owned()
    };
    html!("tr", {
        .class(styles::adm_mobile_row())
        .attr("data-testid", "admin-item")
        .child(html!("td", {.class(styles::adm_td()).class(styles::adm_td_num()).text(&number.to_string())}))
        .child(html!("td", {
            .class(styles::adm_td())
            .class(styles::adm_td_participant())
            .child(html!("div", {
                .class(styles::adm_name_cell())
                .apply_if(named, |b| b.child(avatar_dom(&surname, &first_name, avatar)))
                .child(match name {
                    Some(name) => html!("strong", {.class(styles::adm_item_name()).text(&name)}),
                    None => html!("span", {.class(styles::muted()).text(&format!("Шар №{number}"))}),
                })
            }))
        }))
        .child(html!("td", {
            .class(styles::adm_td())
            .class(styles::adm_td_status())
            .child(html!("span", {
                .class(styles::adm_status(participant_status.tone()))
                .text(participant_status.label())
            }))
        }))
        .child(html!("td", {.class(styles::adm_td()).class(styles::adm_td_num()).class(styles::adm_td_likes()).text(&likes)}))
        .child(html!("td", {
            .class(styles::adm_td())
            .class(styles::adm_td_actions())
            .child(actions_cell(state, participant_status, number, invitation_base, refresh))
        }))
    })
}

/// «Копировать ссылку» и «Ещё» для неоткрытых приглашений, «Вернуть» для отозванных.
/// Копирование и возврат упираются в бэкенд (токены хранятся хешами, восстановления нет).
fn actions_cell(
    state: &AppState,
    participant_status: Status,
    number: i16,
    invitation_base: &str,
    refresh: Rc<dyn Fn(AppState)>,
) -> Dom {
    let more_open = Mutable::new(false);
    let manageable = participant_status == Status::Waiting;
    let revoked = participant_status == Status::Revoked;
    let state = state.clone();
    let invitation_base = invitation_base.to_owned();
    html!("div", {
        .class(styles::adm_row_actions())
        .apply_if(manageable, |b| b
            .child(html!("button", {
                .class(styles::adm_unavailable_button())
                .attr("type", "button")
                .attr("disabled", "")
                .attr("title", "Старые одноразовые ссылки нельзя восстановить: сервер хранит только хеш токена.")
                .text("Копировать ссылку")
            }))
            .child(html!("button", {
                .class(styles::adm_item_button())
                .attr("type", "button")
                .attr_signal("aria-expanded", more_open.signal().map(|open| if open { "true" } else { "false" }))
                .text("Ещё")
                .event(clone!(more_open => move |_: events::Click| more_open.set(!more_open.get())))
            }))
            .child_signal(more_open.signal().map(clone!(state, invitation_base, refresh => move |open| {
                open.then(|| html!("div", {
                    .style("flex-basis", "100%")
                    .child(invitation_actions(&state, number, &invitation_base, refresh.clone()))
                }))
            })))
        )
        .apply_if(revoked, |b| b.child(html!("button", {
            .class(styles::adm_unavailable_button())
            .attr("type", "button")
            .attr("disabled", "")
            .attr("title", "Отозванное приглашение пока нельзя вернуть: сервер не поддерживает восстановление.")
            .text("Вернуть")
        })))
        .apply_if(!manageable && !revoked, |b| b.child(html!("span", {.class(styles::muted()).text("—")})))
    })
}

fn invitation_actions(
    state: &AppState,
    number: i16,
    invitation_base: &str,
    refresh: Rc<dyn Fn(AppState)>,
) -> Dom {
    let reissue_path = format!("{invitation_base}/{number}/reissue");
    let revoke_path = format!("{invitation_base}/{number}/revoke");
    html!("div", {
        .class(styles::adm_more_menu())
        .child(html!("button", {
            .class(styles::adm_item_button())
            .attr("type", "button")
            .text("Перевыпустить ссылку")
            .event(clone!(state, refresh => move |event: events::Click| {
                remember_dialog_trigger(&state, &event);
                let csrf = state.csrf();
                let current = state.clone();
                let refresh = refresh.clone();
                let path = reissue_path.clone();
                spawn_local(async move {
                    match post_json::<serde_json::Value>(&path, &serde_json::json!({}), Some(&csrf)).await {
                        Ok(data) => {
                            let token = data["token"].as_str().unwrap_or_default();
                            let origin = web_sys::window()
                                .map(|window| window.location().origin().unwrap_or_default())
                                .unwrap_or_default();
                            let url = format!("{origin}/#invite={token}");
                            current.admin.invite_url.set(String::new());
                            current.admin.invite_urls.set(vec![InvitationLink {
                                ornament_number: number,
                                url,
                            }]);
                            open_dialog("admin-links-dialog");
                            refresh(current);
                        }
                        Err(error) => set_note(&current, error),
                    }
                });
            }))
        }))
        .child(html!("button", {
            .class(styles::adm_item_button())
            .attr("type", "button")
            .text("Отозвать")
            .event(clone!(state, refresh => move |_: events::Click| {
                let confirmed = web_sys::window()
                    .and_then(|window| window.confirm_with_message(
                        &format!("Отозвать приглашение для шара №{number}? Ссылка перестанет работать.")
                    ).ok())
                    .unwrap_or(false);
                if !confirmed { return; }
                let csrf = state.csrf();
                let current = state.clone();
                let refresh = refresh.clone();
                let path = revoke_path.clone();
                spawn_local(async move {
                    match post_empty(&path, &csrf).await {
                        Ok(()) => refresh(current),
                        Err(error) => set_note(&current, error),
                    }
                });
            }))
        }))
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Status {
    Submitted,
    Filling,
    Online,
    Activated,
    Revoked,
    Waiting,
}

impl Status {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Submitted => "Отправлено",
            Self::Filling => "Пишет сейчас",
            Self::Online => "Онлайн",
            Self::Activated => "Ссылка открыта",
            Self::Revoked => "Отозвано",
            Self::Waiting => "Ссылка не открыта",
        }
    }

    pub(crate) fn tone(self) -> &'static str {
        match self {
            Self::Submitted => "submitted",
            Self::Filling => "filling",
            Self::Online | Self::Activated | Self::Waiting => "waiting",
            Self::Revoked => "revoked",
        }
    }
}

/// Определяет единственный актуальный статус участника с прежним приоритетом состояний.
pub(crate) fn status(participant: &Participant) -> Status {
    if participant.submitted {
        Status::Submitted
    } else if participant.filling {
        Status::Filling
    } else if participant.online {
        Status::Online
    } else if participant.activated {
        Status::Activated
    } else if participant.revoked {
        Status::Revoked
    } else {
        Status::Waiting
    }
}

#[cfg(test)]
mod status_tests {
    use super::{status, Status};
    use crate::models::Participant;

    fn participant(
        activated: bool,
        submitted: bool,
        revoked: bool,
        online: bool,
        filling: bool,
    ) -> Participant {
        Participant {
            ornament_number: 1,
            activated,
            submitted,
            revoked,
            online,
            filling,
            display_name: None,
            surname: None,
            first_name: None,
            avatar_filename: None,
            created_at: 0,
            used_at: None,
            like_count: 0,
        }
    }

    #[test]
    fn maps_participant_states_to_status() {
        assert_eq!(
            status(&participant(false, false, false, false, false)),
            Status::Waiting
        );
        assert_eq!(
            status(&participant(true, false, false, false, false)),
            Status::Activated
        );
        assert_eq!(
            status(&participant(true, false, false, true, false)),
            Status::Online
        );
        assert_eq!(
            status(&participant(true, false, false, true, true)),
            Status::Filling
        );
        assert_eq!(
            status(&participant(true, true, false, false, false)),
            Status::Submitted
        );
        assert_eq!(
            status(&participant(false, false, true, false, false)),
            Status::Revoked
        );
    }

    #[test]
    fn submitted_status_has_highest_priority() {
        assert_eq!(
            status(&participant(true, true, true, true, true)),
            Status::Submitted
        );
    }

    #[test]
    fn filters_group_participants_by_status() {
        use super::filter_matches;
        use crate::state::ParticipantFilter as F;
        let waiting = participant(false, false, false, false, false);
        let opened = participant(true, false, false, false, false);
        let filling = participant(true, false, false, true, true);
        let done = participant(true, true, false, false, false);
        let revoked = participant(false, false, true, false, false);
        assert!([&waiting, &opened, &filling, &done, &revoked]
            .iter()
            .all(|p| filter_matches(F::All, p)));
        assert!(filter_matches(F::Waiting, &waiting) && filter_matches(F::Waiting, &opened));
        assert!(!filter_matches(F::Waiting, &filling) && !filter_matches(F::Waiting, &done));
        assert!(filter_matches(F::Filling, &filling) && !filter_matches(F::Filling, &opened));
        assert!(filter_matches(F::Submitted, &done) && !filter_matches(F::Submitted, &revoked));
        assert!(filter_matches(F::Revoked, &revoked) && !filter_matches(F::Revoked, &waiting));
    }
}
