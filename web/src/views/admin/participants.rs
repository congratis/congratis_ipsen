//! Админка: участники кампании.

use crate::api::admin as admin_api;
use crate::browser::{aria_bool, bind, confirm, copy_text, invite_url};
use crate::data::{load_campaign_participants, load_campaigns, refresh_selected};
use crate::dialog::{open_dialog, remember_dialog_trigger, restore_dialog_focus};
use crate::models::{CampaignAdminItem, InvitationLink, Participant, ParticipantView};
use crate::prelude::*;
use crate::state::{AdminTab, AppState, ParticipantFilter};
use crate::styles;
use crate::util::{run, set_note};
#[cfg(test)]
use std::cmp::Reverse;
use std::ops::RangeInclusive;
use std::rc::Rc;

#[derive(Clone)]
struct CampaignCtx {
    state: AppState,
    id: Rc<str>,
}

use crate::views::admin::campaigns::delete_campaign_dialog;
use crate::views::admin::detail::campaign_detail;
use crate::views::components::{
    avatar_dom, choice_group, choice_group_with_label, choice_option_id, remote_list, table_shell,
    th, th_sr_only, ChoiceLook, ChoiceSemantics,
};

pub(crate) fn campaign_participants_panel(state: AppState) -> Dom {
    html!("section", {
        .class(styles::adm_invite_list())
        .child_signal(state.admin.selected_campaign.signal_cloned().map(clone!(state => move |selected| {
            let state = state.clone();
            selected.map(move |campaign| {
                let active_tab = Mutable::new(phase_tabs(campaign.phase)[0].0);
                let campaign_id: Rc<str> = Rc::from(campaign.id.as_str());
                let campaign_ctx = CampaignCtx { state: state.clone(), id: campaign_id.clone() };
                let campaign_for_tabs = campaign.clone();
                let phase = campaign.phase;
                let notice_hidden = Mutable::new(false);
                let notice_state = state.clone();
                html!("div", {
                    .child(campaign_detail(&state, &campaign))
                    .child_signal(state.admin.campaign_participants.signal_cloned().map(clone!(notice_hidden, notice_state, campaign_id, phase => move |remote| {
                        if phase == congratis_api_types::campaigns::CampaignPhase::Voting {
                            None
                        } else {
                            crate::views::admin::feedback::remote_notice(
                                &remote,
                                "Не удалось загрузить участников",
                                &notice_hidden,
                                {
                                    let state = notice_state.clone();
                                    let id = campaign_id.clone();
                                    move || {
                                        let current = state.clone();
                                        let id = id.clone();
                                        spawn_local(async move { load_campaign_participants(current, &id).await; });
                                    }
                                },
                            )
                        }
                    })))
                    .child(tab_bar(&active_tab, campaign.phase))
                    .child_signal(map_ref! {
                        let phase = futures_signals::signal::always(campaign.phase),
                        let tab = active_tab.signal_cloned() => {
                            if allowed_tab(*phase, *tab) {
                                *tab
                            } else {
                                phase_tabs(*phase)[0].0
                            }
                        }
                    }.map(clone!(campaign_ctx, campaign_for_tabs => move |tab| {
                        Some(html!("div", {
                            .attr("id", "campaign-tabpanel")
                            .attr("role", "tabpanel")
                            .attr("tabindex", "0")
                            .attr("aria-labelledby", &choice_option_id("Разделы кампании", admin_tab_index(tab, campaign_for_tabs.phase)))
                            .child(match tab {
                                AdminTab::Participants => participants_tab(campaign_ctx.clone()),
                                AdminTab::Invitations => invitations_tab(campaign_ctx.clone()),
                                AdminTab::PhaseOverview => voting_phase_tab(&campaign_for_tabs),
                                AdminTab::Leaderboard => presentation_results_tab(&campaign_for_tabs),
                                AdminTab::Settings => settings_tab(&state, &campaign_for_tabs),
                            })
                        }))
                    })))
            })
            })
        })))
    })
}

fn participants_tab(ctx: CampaignCtx) -> Dom {
    let ready_ctx = ctx.clone();
    html!("div", {
        .child_signal(remote_list(
            ctx.state.admin.campaign_participants.signal_cloned(),
            "Загружаем участников…",
            |_| crate::views::admin::feedback::empty_state("Не удалось загрузить участников", "Повторите загрузку с помощью кнопки выше."),
            || crate::views::admin::feedback::empty_state("Участников пока нет", "После активации приглашений участники появятся здесь."),
            move |items| participants_table(ready_ctx.state.clone(), items, ready_ctx.id.clone()),
        ))
    })
}

const INVITE_RANGE: RangeInclusive<i16> =
    congratis_domain::MIN_CAMPAIGN_PARTICIPANTS..=congratis_domain::MAX_CAMPAIGN_PARTICIPANTS;

fn parse_invite_count(value: &str) -> Result<i16, String> {
    value
        .trim()
        .parse::<i16>()
        .ok()
        .filter(|count| INVITE_RANGE.contains(count))
        .ok_or_else(|| {
            format!(
                "Количество новых приглашений должно быть от {} до {}",
                congratis_domain::MIN_CAMPAIGN_PARTICIPANTS,
                congratis_domain::MAX_CAMPAIGN_PARTICIPANTS
            )
        })
}

fn invitations_tab(ctx: CampaignCtx) -> Dom {
    let ready_ctx = ctx.clone();
    html!("section", {
        .class(styles::adm_invitation_tools())
        .child(html!("label", {
            .class(styles::adm_list_label())
            .text(&format!("Количество новых приглашений ({}–{})", congratis_domain::MIN_CAMPAIGN_PARTICIPANTS, congratis_domain::MAX_CAMPAIGN_PARTICIPANTS))
            .child(html!("input", {
                .class(styles::adm_list_input())
                .attr("type", "number").attr("min", &congratis_domain::MIN_CAMPAIGN_PARTICIPANTS.to_string()).attr("max", &congratis_domain::MAX_CAMPAIGN_PARTICIPANTS.to_string()).attr("step", "1")
                .attr("aria-label", "Количество новых приглашений")
                .prop("value", &ctx.state.admin.campaign_invite_count.get_cloned())
                .event(bind(&ctx.state.admin.campaign_invite_count))
            }))
        }))
        .child(html!("button", {
            .class(styles::primary())
            .text("Добавить приглашения")
            .event(clone!(ctx => move |event: events::Click| {
                remember_dialog_trigger(&ctx.state, &event);
                let count = match parse_invite_count(
                    &ctx.state.admin.campaign_invite_count.get_cloned(),
                ) {
                    Ok(count) => count,
                    Err(error) => {
                        set_note(&ctx.state, error);
                        return;
                    }
                };
                let csrf = ctx.state.csrf();
                let campaign_id = ctx.id.clone();
                run(&ctx.state, move |current| async move {
                    let created = admin_api::add_invitations(&campaign_id, count, &csrf).await?;
                    let links = created.into_iter().map(|invitation| InvitationLink {
                        ornament_number: invitation.ornament_number,
                        url: invite_url(&invitation.token),
                    }).collect();
                    current.admin.invite_urls.set(links);
                    open_dialog("admin-links-dialog");
                    load_campaign_participants(current.clone(), &campaign_id).await;
                    load_campaigns(current.clone()).await;
                    Ok(Some("Новые приглашения созданы. Сохраните личные ссылки.".to_owned()))
                });
            }))
        }))
        .child_signal(remote_list(
            ctx.state.admin.campaign_participants.signal_cloned(),
            "Загружаем приглашения…",
            |_| crate::views::admin::feedback::empty_state("Не удалось загрузить приглашения", "Повторите загрузку с помощью кнопки выше."),
            || crate::views::admin::feedback::empty_state("Приглашений пока нет", "Добавьте приглашения, чтобы выдать участникам личные ссылки."),
            move |items| invitations_list(&ready_ctx.state, items, ready_ctx.id.clone()),
        ))
    })
}

/// Отдельный список приглашений: статус, дата выдачи и действия по каждому шару.
fn invitations_list(state: &AppState, mut items: Vec<Participant>, campaign_id: Rc<str>) -> Dom {
    items.sort_by_key(|item| item.ornament_number);
    let total = items.len();
    html!("section", {
        .child(html!("p", {
            .class(styles::muted())
            .text("Ссылка показывается один раз. После выдачи её можно только перевыпустить.")
        }))
        .child(html!("div", {
            .class(styles::adm_invitation_items())
            .children(items.iter().map(|item| {
                invitation_row(state, item, &campaign_id)
            }))
        }))
        .child(html!("p", {
            .class(styles::adm_table_foot())
            .text(&format!("Приглашений: {total}"))
        }))
    })
}

fn invitation_row(state: &AppState, participant: &Participant, campaign_id: &str) -> Dom {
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
        .class(styles::adm_invitation_row())
        .child(html!("div", {
            .class(styles::adm_invitation_details())
            .child(html!("div", {
                .class(styles::adm_invitation_identity())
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
        .child(actions_cell(state, action_status, number, campaign_id))
    })
}

/// Дата выдачи в коротком локализованном формате «выдана 24 ноя».
fn invitation_issued_date(timestamp: i64) -> String {
    let date = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(
        timestamp.saturating_mul(1000) as f64,
    ));
    const MONTHS: [&str; 12] = [
        "янв", "фев", "мар", "апр", "мая", "июн", "июл", "авг", "сен", "окт", "ноя", "дек",
    ];
    let month = MONTHS
        .get(date.get_month() as usize)
        .copied()
        .unwrap_or("дек");
    format!("выдана {} {month}", date.get_date())
}

fn voting_phase_tab(campaign: &CampaignAdminItem) -> Dom {
    html!("section", {
        .class(styles::adm_empty_state())
        .attr("data-testid", "admin-voting-phase-panel")
        .attr("data-phase", "voting")
        .child(html!("div", {
            .class(styles::eyebrow())
            .text(congratis_api_types::campaigns::CampaignPhase::Voting.stage_label())
        }))
        .child(html!("h2", {
            .style("margin", "0")
            .text("Анонимное голосование")
        }))
        .child(html!("p", {
            .style("margin", "0")
            .text(&format!(
                "В кампании отправлено поздравлений: {} из {}.",
                campaign.submitted_count, campaign.participant_count
            ))
        }))
        .child(html!("p", {
            .class(styles::muted())
            .text("Список участников и приглашения скрыты на время голосования. Администратор не может сопоставлять анонимные карточки с их авторами или видеть распределение голосов.")
        }))
        .child(html!("p", {
            .class(styles::muted())
            .text("Административный мониторинг бюджета голосов и хода голосования пока не поддержан отдельным API.")
        }))
    })
}

fn presentation_results_tab(campaign: &CampaignAdminItem) -> Dom {
    html!("section", {
        .class(styles::adm_empty_state())
        .attr("data-testid", "admin-presentation-results-panel")
        .attr("data-phase", "presentation")
        .child(html!("div", {
            .class(styles::eyebrow())
            .text(congratis_api_types::campaigns::CampaignPhase::Presentation.stage_label())
        }))
        .child(html!("h2", {
            .style("margin", "0")
            .text("Итоги кампании")
        }))
        .child(html!("p", {
            .style("margin", "0")
            .text(&format!(
                "Отправлено поздравлений: {} из {}.",
                campaign.submitted_count, campaign.participant_count
            ))
        }))
        .child(html!("p", {
            .class(styles::muted())
            .text("Итоговый рейтинг появится здесь после реализации административного API результатов. Сейчас доступный leaderboard привязан к сессии участника и не может безопасно использоваться для произвольной выбранной кампании.")
        }))
        .child(html!("p", {
            .class(styles::muted())
            .text("Данные о лайках не подменяются нулями и не рассчитываются по неполной административной проекции.")
        }))
    })
}

fn settings_tab(state: &AppState, campaign: &CampaignAdminItem) -> Dom {
    let protected = campaign.id == congratis_domain::LEGACY_CAMPAIGN_ID;
    html!("div", {
        .child(emergency_reissue_panel(state, campaign))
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
            .child(unavailable_button(
                "Сохранить название",
                "Переименование кампании пока не поддерживается серверным API.",
            ))
            .child(html!("h3", {.class(styles::adm_settings_title()).text("Экспорт")}))
            .child(html!("div", {
                .class(styles::adm_links_actions())
                .child(unavailable_button(
                    "Поздравления CSV",
                    "Администратор пока не может читать поздравления именованной кампании: нужен отдельный API.",
                ))
                .child(unavailable_button(
                    "Ссылки CSV",
                    "После выпуска сервер хранит только хеши ссылок; при необходимости выпустите новую ссылку.",
                ))
            }))
        }))
        .child(danger_zone(state, campaign, protected))
    })
}

/// Emergency recovery stays available in every campaign phase without exposing
/// the participant roster during voting or presentation.
fn emergency_reissue_panel(state: &AppState, campaign: &CampaignAdminItem) -> Dom {
    let slot_input = Mutable::new(String::new());
    let campaign_id = campaign.id.clone();
    html!("section", {
        .class(styles::adm_settings())
        .child(html!("h3", {
            .class(styles::adm_settings_title())
            .text("Аварийный сброс приглашения")
        }))
        .child(html!("p", {
            .class(styles::muted())
            .text("Выпустите новую личную ссылку для участника, если старая утекла или потеряна. Все его текущие сессии будут завершены. Работает на любой активной фазе кампании.")
        }))
        .child(html!("label", {
            .class(styles::adm_list_label())
            .text("Номер шара участника")
            .child(html!("input", {
                .class(styles::adm_list_input())
                .attr("type", "number")
                .attr("min", "1")
                .attr("max", "35")
                .attr("step", "1")
                .attr("inputmode", "numeric")
                .attr("aria-label", "Номер шара для аварийного сброса")
                .prop("value", &slot_input.get_cloned())
                .event(clone!(slot_input => move |event: events::Input| {
                    if let Some(input) = event.target().and_then(|target| target.dyn_into::<HtmlInputElement>().ok()) {
                        slot_input.set(input.value());
                    }
                }))
            }))
        }))
        .child(html!("button", {
            .class(styles::adm_item_button())
            .attr("type", "button")
            .text("Перевыпустить ссылку и завершить сессии")
            .event(clone!(state, slot_input, campaign_id => move |_: events::Click| {
                let Ok(number) = slot_input.get_cloned().trim().parse::<i16>() else {
                    set_note(&state, "Введите номер шара от 1 до 35.");
                    return;
                };
                if !(1..=35).contains(&number) {
                    set_note(&state, "Введите номер шара от 1 до 35.");
                    return;
                }
                if !confirm(&format!("Перевыпустить личную ссылку для шара №{number}? Все активные сессии этого участника будут завершены.")) {
                    return;
                }
                let csrf = state.csrf();
                let campaign_id = campaign_id.clone();
                run(&state, move |current| async move {
                    let data = admin_api::reissue(&campaign_id, number, &csrf).await?;
                    current.admin.invite_url.set(String::new());
                    current.admin.invite_urls.set(vec![InvitationLink {
                        ornament_number: number,
                        url: invite_url(&data.token),
                    }]);
                    open_dialog("admin-links-dialog");
                    refresh_selected(current).await;
                    Ok(None)
                });
            }))
        }))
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

fn phase_tabs(
    phase: congratis_api_types::campaigns::CampaignPhase,
) -> &'static [(AdminTab, &'static str)] {
    use congratis_api_types::campaigns::CampaignPhase;
    match phase {
        CampaignPhase::Writing => &ADMIN_WRITING_TAB_OPTIONS,
        CampaignPhase::Voting => &ADMIN_VOTING_TAB_OPTIONS,
        CampaignPhase::Presentation => &ADMIN_PRESENTATION_TAB_OPTIONS,
    }
}

fn allowed_tab(phase: congratis_api_types::campaigns::CampaignPhase, tab: AdminTab) -> bool {
    phase_tabs(phase).iter().any(|(allowed, _)| *allowed == tab)
}

fn admin_tab_index(tab: AdminTab, phase: congratis_api_types::campaigns::CampaignPhase) -> usize {
    phase_tabs(phase)
        .iter()
        .position(|(option, _)| *option == tab)
        .unwrap_or_default()
}

const ADMIN_WRITING_TAB_OPTIONS: [(AdminTab, &str); 3] = [
    (AdminTab::Participants, "Участники"),
    (AdminTab::Invitations, "Приглашения"),
    (AdminTab::Settings, "Настройки"),
];

const ADMIN_VOTING_TAB_OPTIONS: [(AdminTab, &str); 2] = [
    (AdminTab::PhaseOverview, "Голосование"),
    (AdminTab::Settings, "Настройки"),
];

const ADMIN_PRESENTATION_TAB_OPTIONS: [(AdminTab, &str); 2] = [
    (AdminTab::Leaderboard, "Результаты"),
    (AdminTab::Settings, "Настройки"),
];

fn tab_bar(
    active: &Mutable<AdminTab>,
    phase: congratis_api_types::campaigns::CampaignPhase,
) -> Dom {
    choice_group(
        "Разделы кампании",
        phase_tabs(phase),
        active,
        ChoiceLook::Underline,
        ChoiceSemantics::Tab {
            panel_id: "campaign-tabpanel",
        },
    )
}

const FILTERS: [(ParticipantFilter, &str); 5] = [
    (ParticipantFilter::All, "Все"),
    (ParticipantFilter::Submitted, "Отправили"),
    (ParticipantFilter::Filling, "Пишут"),
    (ParticipantFilter::Waiting, "Ждут"),
    (ParticipantFilter::Revoked, "Отозваны"),
];

/// Попадает ли участник в выбранную группу (по единому статусу, см. `status`).
impl ParticipantFilter {
    fn matches(self, participant_status: Status) -> bool {
        match self {
            Self::All => true,
            Self::Submitted => participant_status == Status::Submitted,
            Self::Filling => participant_status == Status::Filling,
            Self::Waiting => matches!(
                participant_status,
                Status::Online | Status::Activated | Status::Waiting
            ),
            Self::Revoked => participant_status == Status::Revoked,
        }
    }
}

fn count_matching(items: &[(Participant, Status)], filter: ParticipantFilter) -> usize {
    items
        .iter()
        .filter(|(_, participant_status)| filter.matches(*participant_status))
        .count()
}

fn filter_bar(filter: &Mutable<ParticipantFilter>, items: &[(Participant, Status)]) -> Dom {
    choice_group_with_label(
        "Фильтр участников",
        &FILTERS,
        filter,
        ChoiceLook::Chip,
        ChoiceSemantics::Toggle,
        |value, label| format!("{label} {}", count_matching(items, value)),
    )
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
                let reminder = reminder.clone();
                spawn_local(async move {
                    set_note(
                        &current,
                        if copy_text(&reminder).await {
                            "Текст напоминания скопирован."
                        } else {
                            "Не удалось скопировать текст. Проверьте разрешение браузера."
                        },
                    );
                });
            }))
        }))
    })
}

/// Таблица участников: №, участник, статус, лайки, действия. Фильтры по группам
/// фильтр выбранной группы хранится в `AdminState`.
pub(crate) fn participants_table(
    state: AppState,
    participants: Vec<Participant>,
    campaign_id: Rc<str>,
) -> Dom {
    let participants = Rc::new(
        participants
            .into_iter()
            .map(|participant| {
                let participant_status = status(&participant);
                (participant, participant_status)
            })
            .collect::<Vec<_>>(),
    );
    let total = participants.len();
    let show_reminder = participants.iter().all(|(item, _)| !item.submitted);
    let filter = state.admin.participant_filter.clone();
    html!("section", {
        .apply_if(show_reminder, |b| b.child(no_greetings_reminder(&state)))
        .child(filter_bar(&filter, &participants))
        .child_signal(filter.signal().map(clone!(state, participants, campaign_id => move |active| {
            let rows = participants
                .iter()
                .filter(|(_, participant_status)| active.matches(*participant_status))
                .collect::<Vec<_>>();
            let shown = rows.len();
            Some(html!("div", {
                .child(table_shell(
                        "Участники кампании",
                        table_head(),
                        html!("tbody", {
                            .class(styles::adm_tbody())
                            .apply_if(rows.is_empty(), |b| b.child(html!("tr", {
                                .child(html!("td", {
                                    .class(styles::adm_td())
                                    .class(styles::muted())
                                    .attr("colspan", "5")
                                    .text("В этой группе пока никого нет")
                                }))
                            })))
                            .children(rows.into_iter().map(|(participant, participant_status)| {
                                participant_row(&state, participant, *participant_status, &campaign_id)
                            }))
                        }),
                ))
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
                th("№"),
                th("Участник"),
                th("Статус"),
                th("Лайки"),
                th_sr_only("Действия"),
            ])
        }))
    })
}

fn participant_row(
    state: &AppState,
    participant: &Participant,
    participant_status: Status,
    campaign_id: &str,
) -> Dom {
    let number = participant.ornament_number;
    let name = participant.display_name().map(str::to_owned);
    let named = participant.surname.is_some() || participant.first_name.is_some();
    let avatar = participant.avatar_url();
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
            .child(actions_cell(state, participant_status, number, campaign_id))
        }))
    })
}

/// «Копировать ссылку» и «Ещё» для неоткрытых приглашений, «Вернуть» для отозванных.
/// Копирование и возврат упираются в бэкенд (токены хранятся хешами, восстановления нет).
fn actions_cell(
    state: &AppState,
    participant_status: Status,
    number: i16,
    campaign_id: &str,
) -> Dom {
    match participant_status {
        Status::Waiting => waiting_actions(state, number, campaign_id),
        Status::Revoked => html!("div", {
            .class(styles::adm_row_actions())
            .child(unavailable_button(
                "Вернуть",
                "Отозванное приглашение пока нельзя вернуть: сервер не поддерживает восстановление.",
            ))
        }),
        Status::Submitted | Status::Filling | Status::Online | Status::Activated => {
            html!("div", {
                .class(styles::adm_row_actions())
                .child(html!("span", {
                    .class(styles::muted())
                    .text("—")
                }))
            })
        }
    }
}

fn waiting_actions(state: &AppState, number: i16, campaign_id: &str) -> Dom {
    let more_open = Mutable::new(false);
    let state = state.clone();
    let campaign_id = campaign_id.to_owned();
    let trigger_id = format!("invitation-actions-trigger-{number}");
    let menu_id = format!("invitation-actions-{number}");
    html!("div", {
        .class(styles::adm_row_actions())
        .event(clone!(more_open, trigger_id => move |event: events::KeyDown| {
            if event.key() == "Escape" && more_open.get() {
                event.prevent_default();
                more_open.set(false);
                let id = trigger_id.clone();
                crate::browser::after_frames(1, move || crate::browser::focus_id(&id));
            }
        }))
        .child(unavailable_button(
            "Копировать ссылку",
            "Сервер хранит только хеш ссылки; при необходимости выпустите новую.",
        ))
        .child(html!("button", {
            .class(styles::adm_item_button())
            .attr("type", "button")
            .attr("id", &trigger_id)
            .attr("aria-controls", &menu_id)
            .attr_signal("aria-expanded", aria_bool(more_open.signal()))
            .text("Ещё")
            .event(clone!(state, more_open => move |event: events::Click| {
                remember_dialog_trigger(&state, &event);
                more_open.set(!more_open.get());
            }))
        }))
        .child(html!("div", {
            .style_signal("display", more_open.signal().map(|open| if open { "flex" } else { "none" }))
            .class(styles::adm_invitation_menu())
            .attr("id", &menu_id)
            .attr("role", "group")
            .attr("aria-label", &format!("Действия для шара №{number}"))
            .child(invitation_actions(&state, number, &campaign_id))
        }))
    })
}

fn invitation_actions(state: &AppState, number: i16, campaign_id: &str) -> Dom {
    let campaign_id = campaign_id.to_owned();
    html!("div", {
        .class(styles::adm_more_menu())
        .child(html!("button", {
            .class(styles::adm_item_button())
            .attr("type", "button")
            .text("Перевыпустить ссылку")
            .event(clone!(state, campaign_id => move |_: events::Click| {
                let csrf = state.csrf();
                let campaign_id = campaign_id.clone();
                run(&state, move |current| async move {
                    let data = admin_api::reissue(&campaign_id, number, &csrf).await?;
                    let url = invite_url(&data.token);
                    current.admin.invite_url.set(String::new());
                    current.admin.invite_urls.set(vec![InvitationLink {
                        ornament_number: number,
                        url,
                    }]);
                    open_dialog("admin-links-dialog");
                    refresh_selected(current).await;
                    Ok(None)
                });
            }))
        }))
        .child(html!("button", {
            .class(styles::adm_item_button())
            .attr("type", "button")
            .text("Отозвать")
            .event(clone!(state, campaign_id => move |_: events::Click| {
                let confirmed = confirm(&format!("Отозвать приглашение для шара №{number}? Ссылка перестанет работать."));
                if !confirmed { return; }
                let csrf = state.csrf();
                let campaign_id = campaign_id.clone();
                run(&state, move |current| async move {
                    admin_api::revoke(&campaign_id, number, &csrf).await?;
                    refresh_selected(current.clone()).await;
                    restore_dialog_focus(&current);
                    Ok(None)
                });
            }))
        }))
    })
}

fn unavailable_button(label: &str, reason: &str) -> Dom {
    html!("button", {
        .class(styles::adm_unavailable_button())
        .attr("type", "button")
        .attr("disabled", "")
        .attr("title", reason)
        .text(label)
    })
}

#[cfg(test)]
fn ranking(mut participants: Vec<Participant>) -> Vec<Participant> {
    participants.retain(|participant| participant.submitted && participant.like_count > 0);
    participants
        .sort_by_key(|participant| (Reverse(participant.like_count), participant.ornament_number));
    participants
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
    use super::{parse_invite_count, ranking, status, Status};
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
    fn invite_count_parser_trims_and_enforces_campaign_bounds() {
        assert_eq!(parse_invite_count(" 5 "), Ok(5));
        assert!(parse_invite_count("0").is_err());
        assert!(parse_invite_count("not-a-number").is_err());
        assert!(parse_invite_count("999999").is_err());
    }

    #[test]
    fn ranking_filters_before_sorting_and_breaks_ties_by_ornament() {
        let mut low = participant(false, true, false, false, false);
        low.ornament_number = 9;
        low.like_count = 2;
        let mut high_tie = participant(false, true, false, false, false);
        high_tie.ornament_number = 3;
        high_tie.like_count = 5;
        let mut high = participant(false, true, false, false, false);
        high.ornament_number = 1;
        high.like_count = 5;
        let mut unsubmitted = participant(false, false, false, false, false);
        unsubmitted.ornament_number = 0;
        unsubmitted.like_count = 100;
        let mut no_likes = participant(false, true, false, false, false);
        no_likes.ornament_number = 2;
        let ranked = ranking(vec![low, high_tie, unsubmitted, no_likes, high]);
        assert_eq!(
            ranked.iter().map(|p| p.ornament_number).collect::<Vec<_>>(),
            vec![1, 3, 9]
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
        use crate::state::ParticipantFilter as F;
        let waiting = participant(false, false, false, false, false);
        let opened = participant(true, false, false, false, false);
        let filling = participant(true, false, false, true, true);
        let done = participant(true, true, false, false, false);
        let revoked = participant(false, false, true, false, false);
        let matches = |filter: crate::state::ParticipantFilter, participant: &Participant| {
            filter.matches(status(participant))
        };
        assert!([&waiting, &opened, &filling, &done, &revoked]
            .iter()
            .all(|participant| matches(F::All, participant)));
        assert!(matches(F::Waiting, &waiting) && matches(F::Waiting, &opened));
        assert!(!matches(F::Waiting, &filling) && !matches(F::Waiting, &done));
        assert!(matches(F::Filling, &filling) && !matches(F::Filling, &opened));
        assert!(matches(F::Submitted, &done) && !matches(F::Submitted, &revoked));
        assert!(matches(F::Revoked, &revoked) && !matches(F::Revoked, &waiting));
    }
}
