//! Админка: участники кампании.

use crate::api::{post_empty, post_json};
use crate::data::{load_campaign_participants, load_campaigns};
use crate::models::{CreatedInvitation, InvitationLink, Participant};
use crate::prelude::*;
use crate::state::AppState;
use crate::styles;
use crate::util::set_note;

pub(crate) fn campaign_participants_panel(state: AppState) -> Dom {
    html!("section", {
        .class(styles::admin_invite_list())
        .child_signal(state.admin.selected_campaign.signal_cloned().map(clone!(state => move |selected| {
            selected.map(|campaign| {
                let campaign_id = campaign.id.clone();
                html!("div", {
                    .child(html!("h2", {.class(styles::admin_list_title()).text(&format!("Участники: {} · Онлайн: {}", campaign.name, campaign.online_count))}))
                    .child(html!("button", {
                        .class(styles::secondary())
                        .text("К списку кампаний")
                        .event(clone!(state => move |_: events::Click| {
                            state.admin.selected_campaign.set(None);
                            state.admin.campaign_participants.set(None);
                        }))
                    }))
                    .child(html!("div", {
                        .child(html!("label", {
                            .class(styles::admin_list_label())
                            .text("Количество новых приглашений (1–35)")
                            .child(html!("input", {
                                .class(styles::admin_list_input())
                                .attr("type", "number").attr("min", "1").attr("max", "35").attr("step", "1")
                                .attr("aria-label", "Количество новых приглашений")
                                .prop("value", &state.admin.campaign_invite_count.get_cloned())
                                .event(clone!(state => move |event: events::Input| {
                                    if let Some(target) = event.target() {
                                        if let Ok(input) = target.dyn_into::<HtmlInputElement>() { state.admin.campaign_invite_count.set(input.value()); }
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
                                            set_note(&current, "Новые приглашения созданы. Сохраните одноразовые ссылки.");
                                            load_campaign_participants(current.clone(), &refresh_campaign_id).await;
                                            load_campaigns(current.clone()).await;
                                        }
                                        Err(error) => set_note(&current, error),
                                    }
                                });
                            }))
                        }))
                    }))
                    .child_signal(state.admin.campaign_participants.signal_cloned().map(clone!(state, campaign_id => move |participants| {
                        Some(match participants {
                            None => html!("p", {.class(styles::muted()).text("Загружаем участников…")}),
                            Some(items) => {
                                let refresh_campaign_id = campaign_id.clone();
                                let refresh: Rc<dyn Fn(AppState)> = Rc::new(move |current| {
                                    let campaign_id = refresh_campaign_id.clone();
                                    spawn_local(async move {
                                        load_campaign_participants(current.clone(), &campaign_id).await;
                                        load_campaigns(current).await;
                                    });
                                });
                                participants_grid(
                                    state.clone(),
                                    items,
                                    format!("/api/admin/campaigns/{campaign_id}/invitations"),
                                    refresh,
                                    true,
                                )
                            },
                        })
                    })))
                })
            })
        })))
    })
}

pub(crate) fn participants_grid(
    state: AppState,
    participants: Vec<Participant>,
    invitation_base: String,
    refresh: Rc<dyn Fn(AppState)>,
    show_like_count: bool,
) -> Dom {
    html!("div", {
        .class(styles::admin_grid())
        .children(participants.into_iter().map(clone!(state, invitation_base, refresh => move |participant| {
            let number = participant.ornament_number;
            let display_name = participant.display_name.unwrap_or_default();
            let status = if participant.submitted {
                "Поздравление опубликовано"
            } else if participant.filling {
                "Заполняет приглашение сейчас"
            } else if participant.online {
                "Сейчас онлайн"
            } else if participant.activated {
                "Приглашение активировано"
            } else if participant.revoked {
                "Приглашение отозвано"
            } else {
                "Ожидает участника"
            };
            let like_count = participant.like_count;
            html!("div", {
                .class(styles::admin_item())
        .attr("data-testid", "admin-item")
                .child(html!("strong", {.class(styles::admin_item_name()).text(&format!("Шар №{number}"))}))
                .child(html!("small", {.class(styles::admin_item_note()).text(status)}))
                .child(html!("small", {.class(styles::admin_item_note()).text(&display_name)}))
                .child_signal(futures_signals::signal::always(
                    if show_like_count && participant.submitted {
                        Some(html!("small", {.class(styles::admin_like_count()).text(&format!("♥ {like_count} лайков"))}))
                    } else {
                        None
                    }
                ))
                .children(if !participant.activated && !participant.submitted && !participant.revoked {
                    vec![
                        html!("button", {
                            .class(styles::admin_item_button())
                            .text("Перевыпустить ссылку")
                            .event(clone!(state, invitation_base, refresh => move |_: events::Click| {
                                let csrf = state.csrf();
                                let current = state.clone();
                                let refresh = refresh.clone();
                                let path = format!("{invitation_base}/{number}/reissue");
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
                        }),
                        html!("button", {
                            .class(styles::admin_item_button())
                            .text("Отозвать")
                            .event(clone!(state, invitation_base, refresh => move |_: events::Click| {
                                let confirmed = web_sys::window()
                                    .and_then(|window| window.confirm_with_message(
                                        &format!("Отозвать приглашение для шара №{number}? Ссылка перестанет работать.")
                                    ).ok())
                                    .unwrap_or(false);
                                if !confirmed { return; }
                                let csrf = state.csrf();
                                let current = state.clone();
                                let refresh = refresh.clone();
                                let path = format!("{invitation_base}/{number}/revoke");
                                spawn_local(async move {
                                    match post_empty(&path, &csrf).await {
                                        Ok(()) => refresh(current),
                                        Err(error) => set_note(&current, error),
                                    }
                                });
                            }))
                        }),
                    ]
                } else { vec![] })
            })
        })))
    })
}
