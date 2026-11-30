//! Админка: участники кампании.

use crate::api::{post_empty, post_json};
use crate::data::{load_campaign_participants, load_campaigns};
use crate::models::{CampaignAdminItem, CreatedInvitation, InvitationLink, Participant};
use crate::prelude::*;
use crate::state::AppState;
use crate::styles;
use crate::util::set_note;
use crate::views::admin::detail::campaign_detail;
use crate::dialog::open_dialog;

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
                    .child(tab_bar(&active_tab))
                    .child_signal(active_tab.signal_cloned().map(clone!(state, campaign_id, campaign_for_tabs => move |tab| {
                        Some(match tab.as_str() {
                            "participants" => participants_tab(&state, &campaign_id),
                            "invitations" => invitations_tab(&state, &campaign_id),
                            "leaderboard" => leaderboard_tab(&state),
                            _ => settings_tab(&campaign_for_tabs),
                        })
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
        .child_signal(state.admin.campaign_participants.signal_cloned().map(clone!(state, campaign_id => move |participants| {
            Some(match participants {
                None => html!("p", {.class(styles::muted()).text("Загружаем участников…")}),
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
                    participants_grid(state.clone(), items, format!("/api/admin/campaigns/{campaign_id}/invitations"), refresh, true, false)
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
            .event(clone!(state, campaign_id => move |_: events::Click| {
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
        .child_signal(state.admin.campaign_participants.signal_cloned().map(clone!(state, campaign_id => move |participants| {
            Some(match participants {
                None => html!("p", {.class(styles::muted()).text("Загружаем приглашения…")}),
                Some(items) if !items.iter().any(|item| !item.activated && !item.submitted && !item.revoked) => crate::views::admin::feedback::empty_state("Нет доступных приглашений", "Все выпущенные приглашения уже активированы, использованы или отозваны."),
                Some(items) => {
                    let refresh_campaign_id = campaign_id.clone();
                    let refresh: Rc<dyn Fn(AppState)> = Rc::new(move |current| {
                        let campaign_id = refresh_campaign_id.clone();
                        spawn_local(async move {
                            load_campaign_participants(current.clone(), &campaign_id).await;
                            load_campaigns(current).await;
                        });
                    });
                    participants_grid(state.clone(), items, format!("/api/admin/campaigns/{campaign_id}/invitations"), refresh, false, true)
                },
            })
        })))
    })
}


fn leaderboard_tab(state: &AppState) -> Dom {
    html!("div", {
        .child_signal(state.admin.campaign_participants.signal_cloned().map(|participants| {
            Some(match participants {
                None => html!("p", {.class(styles::muted()).text("Загружаем рейтинг…")}),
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
        }))
    })
}

fn settings_tab(campaign: &CampaignAdminItem) -> Dom {
    html!("section", {
        .class(styles::adm_settings())
        .child(html!("h3", {
            .style("margin", "0 0 14px")
            .style("font", "600 20px 'Playfair Display',serif")
            .text("Параметры кампании")
        }))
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
        .child(html!("label", {
            .class(styles::adm_list_label())
            .text("Количество участников")
            .child(html!("input", {
                .class(styles::adm_list_input())
                .attr("type", "number")
                .attr("readonly", "")
                .prop("value", &campaign.participant_count.to_string())
            }))
        }))
        .child(html!("p", {
            .class(styles::muted())
            .text("Изменение названия и размера кампании пока не поддерживается серверным API.")
        }))
    })
}

fn tab_bar(active: &Mutable<String>) -> Dom {
    html!("nav", {
        .class(styles::adm_tabs())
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
        .attr_signal("aria-selected", active.signal_cloned().map(move |selected| if selected == id { "true" } else { "false" }))
        .style_signal("color", active.signal_cloned().map(move |selected| if selected == id { "var(--cream)" } else { "var(--muted)" }))
        .style_signal("border-bottom-color", active.signal_cloned().map(move |selected| if selected == id { "var(--gold)" } else { "transparent" }))
        .text(label)
        .event(clone!(active => move |_: events::Click| active.set(id.to_owned())))
    })
}

pub(crate) fn participants_grid(
    state: AppState,
    participants: Vec<Participant>,
    invitation_base: String,
    refresh: Rc<dyn Fn(AppState)>,
    show_like_count: bool,
    show_invitation_actions: bool,
) -> Dom {
    html!("div", {
        .class(styles::adm_grid())
        .children(participants.into_iter().map(clone!(state, invitation_base, refresh => move |participant| {
            let number = participant.ornament_number;
            let display_name = participant.display_name.clone().unwrap_or_default();
            let participant_status = status(&participant);
            let like_count = participant.like_count;
            let can_manage_invitation = show_invitation_actions && !participant.activated && !participant.submitted && !participant.revoked;
            let more_open = Mutable::new(false);
            html!("article", {
                .class(styles::adm_item())
                .attr("data-testid", "admin-item")
                .child(html!("strong", {.class(styles::adm_item_name()).text(&format!("Шар №{number}"))}))
                .child(html!("span", {.class(styles::adm_status(participant_status.tone())).text(participant_status.label())}))
                .child(html!("small", {.class(styles::adm_item_note()).text(&display_name)}))
                .apply_if(show_like_count && participant.submitted, |b| {
                    b.child(html!("small", {.class(styles::adm_like_count()).text(&format!("♥ {like_count} лайков"))}))
                })
                .apply_if(can_manage_invitation, |b| {
                    b.child(html!("button", {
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
                        open.then(|| invitation_actions(&state, number, &invitation_base, refresh.clone()))
                    })))
                })
            })
        })))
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
            .event(clone!(state, refresh => move |_: events::Click| {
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
                            current.admin.invite_url.set(url.clone());
                            set_note(&current, format!("Одноразовая ссылка для шара №{number}: {url}"));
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
            Self::Submitted => "Поздравление опубликовано",
            Self::Filling => "Заполняет приглашение сейчас",
            Self::Online => "Сейчас онлайн",
            Self::Activated => "Приглашение активировано",
            Self::Revoked => "Приглашение отозвано",
            Self::Waiting => "Ожидает участника",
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

    fn participant(activated: bool, submitted: bool, revoked: bool, online: bool, filling: bool) -> Participant {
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
        assert_eq!(status(&participant(false, false, false, false, false)), Status::Waiting);
        assert_eq!(status(&participant(true, false, false, false, false)), Status::Activated);
        assert_eq!(status(&participant(true, false, false, true, false)), Status::Online);
        assert_eq!(status(&participant(true, false, false, true, true)), Status::Filling);
        assert_eq!(status(&participant(true, true, false, false, false)), Status::Submitted);
        assert_eq!(status(&participant(false, false, true, false, false)), Status::Revoked);
    }

    #[test]
    fn submitted_status_has_highest_priority() {
        assert_eq!(status(&participant(true, true, true, true, true)), Status::Submitted);
    }
}
