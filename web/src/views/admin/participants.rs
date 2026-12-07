//! Админка: участники кампании.

use crate::api::admin as admin_api;
use crate::browser::{aria_bool, bind, confirm, copy_text, invite_url};
use crate::data::{load_campaign_participants, load_campaigns, refresh_selected};
use crate::dialog::{open_admin_dialog, remember_dialog_trigger, restore_dialog_focus};
#[cfg(test)]
use crate::models::Participant;
use crate::models::{CampaignItemState, InvitationLink, ParticipantItemState};
use crate::prelude::*;
use crate::state::{AdminTab, AppState, ParticipantFilter};
use crate::styles;
use crate::util::{run, set_note};
use futures_signals::signal::Signal;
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
    avatar_row_dom, choice_group, choice_group_with_label, choice_option_id, table_shell, th,
    th_sr_only, ChoiceLook, ChoiceSemantics,
};

pub(crate) fn campaign_participants_panel(state: AppState) -> Dom {
    html!("section", {
        .class(styles::adm_invite_list())
        .child_signal(state.admin.selected_id.signal_cloned().dedupe_cloned().map(clone!(state => move |selected_id| {
            let state = state.clone();
            selected_id.and_then(|id| state.admin.campaign_by_id(&id)).map(move |campaign_row| {
                // Разовое чтение: стартовая вкладка выбирается один раз при выборе кампании.
                let active_tab = Mutable::new(phase_tabs(campaign_row.phase.get())[0].0);
                let campaign_id: Rc<str> = Rc::from(campaign_row.id.as_str());
                let campaign_ctx = CampaignCtx { state: state.clone(), id: campaign_id.clone() };
                let campaign_row_for_tabs = campaign_row.clone();
                let notice_hidden = Mutable::new(false);
                let notice_state = state.clone();
                html!("div", {
                    .child(campaign_detail(&state, &campaign_row))
                    .child_signal(map_ref! {
                        let remote = state.admin.campaign_participants_status.signal_cloned(),
                        let phase = campaign_row.phase.signal() =>
                            (*phase != congratis_api_types::campaigns::CampaignPhase::Voting).then(|| remote.clone())
                    }.map(clone!(notice_hidden, notice_state, campaign_id => move |remote| {
                        remote.and_then(|remote| crate::views::admin::feedback::remote_notice(
                            &remote,
                            "Не удалось загрузить участников",
                            &notice_hidden,
                            {
                                let state = notice_state.clone();
                                let id = campaign_id.clone();
                                move || {
                                    let current = state.clone();
                                    let id = id.clone();
                                    state.session_tasks.clone().spawn(async move { load_campaign_participants(current, &id).await; });
                                }
                            },
                        ))
                    })))
                    .child_signal(campaign_row.phase.signal().map(clone!(active_tab => move |phase| {
                        Some(tab_bar(&active_tab, phase))
                    })))
                    .child_signal(map_ref! {
                        let phase = campaign_row_for_tabs.phase.signal(),
                        let tab = active_tab.signal_cloned() => {
                            let effective = if allowed_tab(*phase, *tab) { *tab } else { phase_tabs(*phase)[0].0 };
                            (*phase, effective)
                        }
                    }.map(clone!(campaign_ctx, campaign_row_for_tabs, state => move |(phase, tab)| {
                        let campaign = campaign_row_for_tabs.clone();
                        Some(html!("div", {
                            .attr("id", "campaign-tabpanel")
                            .attr("role", "tabpanel")
                            .attr("tabindex", "0")
                            .attr("aria-labelledby", &choice_option_id("Разделы кампании", admin_tab_index(tab, phase)))
                            .child(match tab {
                                AdminTab::Participants => participants_tab(campaign_ctx.clone()),
                                AdminTab::Invitations => invitations_tab(campaign_ctx.clone(), &campaign),
                                AdminTab::PhaseOverview => voting_phase_tab(&campaign),
                                AdminTab::Leaderboard => presentation_results_tab(&campaign),
                                AdminTab::Settings => settings_tab(&state, &campaign),
                            })
                        }))
                    })))
            })
            })
        })))
    })
}

fn participants_tab(ctx: CampaignCtx) -> Dom {
    let state = ctx.state.clone();
    html!("div", {
        // Keep the table mounted across refreshes. The status signal controls only
        // the auxiliary message; keyed rows remain owned by MutableVec.
        .child_signal(state.admin.campaign_participants_status.signal_cloned().map(|remote| {
            match remote {
                crate::state::Remote::Loading => Some(crate::views::admin::feedback::empty_state(
                    "Загружаем участников…",
                    "Список появится после завершения загрузки.",
                )),
                crate::state::Remote::Failed(_) => Some(crate::views::admin::feedback::empty_state(
                    "Не удалось загрузить участников",
                    "Повторите загрузку с помощью кнопки выше.",
                )),
                crate::state::Remote::Ready { .. } => None,
            }
        }))
        .child(participants_table(state, ctx.id.clone()))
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

fn invitations_tab(ctx: CampaignCtx, campaign: &CampaignItemState) -> Dom {
    html!("div", {
        // Новые приглашения добавляются только на этапе написания поздравлений.
        .child_signal(campaign.phase.signal().map(clone!(ctx => move |phase| {
            (phase == congratis_api_types::campaigns::CampaignPhase::Writing)
                .then(|| add_invitations_tools(&ctx))
        })))
        .child(crate::views::admin::links_page::links_page(&ctx.state, campaign))
    })
}

fn add_invitations_tools(ctx: &CampaignCtx) -> Dom {
    html!("section", {
        .class(styles::adm_invitation_tools())
        .child(html!("label", {
            .class(styles::adm_list_label())
            .text(&format!("Количество новых приглашений ({}–{})", congratis_domain::MIN_CAMPAIGN_PARTICIPANTS, congratis_domain::MAX_CAMPAIGN_PARTICIPANTS))
            .child(html!("input", {
                .class(styles::adm_list_input())
                .attr("type", "number").attr("min", &congratis_domain::MIN_CAMPAIGN_PARTICIPANTS.to_string()).attr("max", &congratis_domain::MAX_CAMPAIGN_PARTICIPANTS.to_string()).attr("step", "1")
                .attr("aria-label", "Количество новых приглашений")
                .prop_signal("value", ctx.state.admin.campaign_invite_count.signal_cloned())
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
                let Some(session) = ctx.state.authenticated_session() else {
                    return;
                };
                let campaign_id = ctx.id.clone();
                run(&ctx.state, move |current| async move {
                    let result = admin_api::add_invitations(&campaign_id, count, &csrf).await;
                    if !current.is_authenticated_session(&session) {
                        return Ok(None);
                    }
                    let created = result?;
                    let links = created.into_iter().map(|invitation| InvitationLink {
                        ornament_number: invitation.ornament_number,
                        url: invite_url(&invitation.token),
                    }).collect();
                    current.admin.invite_urls.set(links);
                    open_admin_dialog(&current, "admin-links-dialog");
                    let refresh_state = current.clone();
                    let refresh_campaign_id = campaign_id.clone();
                    current.session_tasks.clone().spawn(async move {
                        load_campaign_participants(refresh_state.clone(), &refresh_campaign_id).await;
                        load_campaigns(refresh_state).await;
                    });
                    Ok(Some("Новые приглашения созданы. Ссылки доступны на этой странице в любой момент.".to_owned()))
                });
            }))
        }))
    })
}

fn voting_phase_tab(campaign: &CampaignItemState) -> Dom {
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
            .text_signal(map_ref! {
                let submitted = campaign.submitted_count.signal(),
                let total = campaign.participant_count.signal() =>
                    format!("В кампании отправлено поздравлений: {} из {}.", submitted, total)
            })
        }))
        .child(html!("p", {
            .class(styles::muted())
            .text("Анонимность голосования действует для участников. Личные ссылки, входы и активность участников доступны во вкладке «Ссылки».")
        }))
        .child(html!("p", {
            .class(styles::muted())
            .text("Административный мониторинг бюджета голосов и хода голосования пока не поддержан отдельным API.")
        }))
    })
}

fn presentation_results_tab(campaign: &CampaignItemState) -> Dom {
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
            .text_signal(map_ref! {
                let submitted = campaign.submitted_count.signal(),
                let total = campaign.participant_count.signal() =>
                    format!("Отправлено поздравлений: {} из {}.", submitted, total)
            })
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

fn settings_tab(state: &AppState, campaign: &CampaignItemState) -> Dom {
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
                    .prop_signal("value", campaign.name.signal_cloned())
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
            }))
        }))
        .child(danger_zone(state, campaign, protected))
    })
}

/// Emergency recovery stays available in every campaign phase without exposing
/// the participant roster during voting or presentation.
fn emergency_reissue_panel(state: &AppState, campaign: &CampaignItemState) -> Dom {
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
                .prop_signal("value", slot_input.signal_cloned())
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
                let Some(session) = state.authenticated_session() else {
                    return;
                };
                let campaign_id = campaign_id.clone();
                run(&state, move |current| async move {
                    let result = admin_api::reissue(&campaign_id, number, &csrf).await;
                    if !current.is_authenticated_session(&session) {
                        return Ok(None);
                    }
                    let data = result?;
                    current.admin.invite_url.set(String::new());
                    current.admin.invite_urls.set(vec![InvitationLink {
                        ornament_number: number,
                        url: invite_url(&data.token),
                    }]);
                    open_admin_dialog(&current, "admin-links-dialog");
                    current.session_tasks.clone().spawn(async move {
                        refresh_selected(current).await;
                    });
                    Ok(None)
                });
            }))
        }))
    })
}

/// Удаление кампании: единственное место, откуда оно запускается.
fn danger_zone(state: &AppState, campaign: &CampaignItemState, protected: bool) -> Dom {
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
    (AdminTab::Invitations, "Ссылки"),
    (AdminTab::Settings, "Настройки"),
];

const ADMIN_VOTING_TAB_OPTIONS: [(AdminTab, &str); 3] = [
    (AdminTab::PhaseOverview, "Голосование"),
    (AdminTab::Invitations, "Ссылки"),
    (AdminTab::Settings, "Настройки"),
];

const ADMIN_PRESENTATION_TAB_OPTIONS: [(AdminTab, &str); 3] = [
    (AdminTab::Leaderboard, "Результаты"),
    (AdminTab::Invitations, "Ссылки"),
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

fn count_matching(items: &[Status], filter: ParticipantFilter) -> usize {
    items
        .iter()
        .filter(|participant_status| filter.matches(**participant_status))
        .count()
}

fn filter_bar(filter: &Mutable<ParticipantFilter>, items: &[Status]) -> Dom {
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
/// Текст напоминания участникам. Имя неизвестно, пока кампания не найдена в списке.
fn reminder_text(campaign_name: Option<&str>) -> String {
    let name = campaign_name.unwrap_or("нашей ёлке");
    format!(
        "Привет! Приглашаем тебя оставить поздравление в кампании «{name}». Открой личную ссылку и добавь своё пожелание. Будем рады твоему участию!"
    )
}

fn no_greetings_reminder(state: &AppState, campaign_id: Rc<str>) -> Dom {
    let state = state.clone();
    html!("section", {
        .class(styles::adm_empty_state())
        .child(html!("strong", {.text("Пока никто не отправил поздравление")}))
        .child(html!("p", {.text("Отправь участникам короткое напоминание о личных приглашениях.")}))
        .child(html!("button", {
            .class(styles::adm_header_button())
            .attr("type", "button")
            .text("Копировать текст напоминания")
            .event(clone!(state, campaign_id => move |_: events::Click| {
                // Текст нигде не показывается, поэтому имя читается в момент копирования.
                let name = state.admin.campaign_by_id(&campaign_id).map(|campaign| campaign.name.get_cloned());
                let reminder = reminder_text(name.as_deref());
                let note = state.note.clone();
                state.session_tasks.clone().spawn(async move {
                    note.set(if copy_text(&reminder).await {
                        "Текст напоминания скопирован.".to_owned()
                    } else {
                        "Не удалось скопировать текст. Проверьте разрешение браузера.".to_owned()
                    });
                });
            }))
        }))
    })
}

/// Таблица участников: №, участник, статус, лайки, действия. Фильтры по группам
/// фильтр выбранной группы хранится в `AdminState`.
pub(crate) fn participants_table(state: AppState, campaign_id: Rc<str>) -> Dom {
    let filter = state.admin.participant_filter.clone();
    let filter_state = filter.clone();
    html!("section", {
        // These controls are derived from the live keyed collection, not a DTO
        // snapshot captured when the table was first built.
        .child_signal(
            state
                .admin
                .campaign_participants
                .signal_vec_cloned()
                .map_signal(|participant| participant_status_signal(&participant))
                .to_signal_cloned()
                .map(clone!(state, filter_state, campaign_id => move |statuses| {
                    let show_reminder = statuses.iter().all(|status| *status != Status::Submitted);
                    Some(html!("div", {
                        .apply_if(show_reminder, |b| b.child(no_greetings_reminder(&state, campaign_id.clone())))
                        .child(filter_bar(&filter_state, &statuses))
                    }))
                }))
        )
        .child(table_shell(
            "Участники кампании",
            table_head(),
            html!("tbody", {
                .class(styles::adm_tbody())
                .children_signal_vec(
                    state.admin.campaign_participants.signal_vec_cloned()
                        .filter_signal_cloned(clone!(filter => move |participant| {
                            let participant_status = participant_status_signal(participant);
                            map_ref! {
                                let status = participant_status,
                                let active = filter.signal() => active.matches(*status)
                            }
                        }))
                        .map(clone!(state, campaign_id => move |participant| {
                            participant_row(&state, participant, &campaign_id)
                        }))
                )
            }),
        ))
        .child(html!("p", {
            .class(styles::adm_table_foot())
            .text_signal(map_ref! {
                let statuses = state
                    .admin
                    .campaign_participants
                    .signal_vec_cloned()
                    .map_signal(|participant| participant_status_signal(&participant))
                    .to_signal_cloned(),
                let active_filter = filter.signal() => {
                    let total = statuses.len();
                    let visible = statuses
                        .iter()
                        .filter(|status| active_filter.matches(**status))
                        .count();
                    format!(
                        "Показано {visible} из {total} · ссылки можно скопировать только сразу после выдачи, дальше доступно лишь перевыпустить"
                    )
                }
            })
        }))
    })
}

fn participant_status_signal(
    participant: &ParticipantItemState,
) -> impl Signal<Item = Status> + 'static {
    let submitted = participant.submitted.clone();
    let filling = participant.filling.clone();
    let online = participant.online.clone();
    let activated = participant.activated.clone();
    let revoked = participant.revoked.clone();
    map_ref! {
        let submitted = submitted.signal(),
        let filling = filling.signal(),
        let online = online.signal(),
        let activated = activated.signal(),
        let revoked = revoked.signal() =>
            if *submitted {
                Status::Submitted
            } else if *filling {
                Status::Filling
            } else if *online {
                Status::Online
            } else if *activated {
                Status::Activated
            } else if *revoked {
                Status::Revoked
            } else {
                Status::Waiting
            }
    }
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

fn participant_row(state: &AppState, participant: ParticipantItemState, campaign_id: &str) -> Dom {
    let number = participant.ornament_number;
    let status_class_submitted =
        participant_status_signal(&participant).map(|status| status == Status::Submitted);
    let status_class_filling =
        participant_status_signal(&participant).map(|status| status == Status::Filling);
    let status_class_waiting = participant_status_signal(&participant)
        .map(|status| matches!(status, Status::Online | Status::Activated | Status::Waiting));
    let status_class_revoked =
        participant_status_signal(&participant).map(|status| status == Status::Revoked);
    let status_label = participant_status_signal(&participant).map(|status| status.label());
    let status_actions = participant_status_signal(&participant);
    let action_state = state.clone();
    let action_campaign_id = campaign_id.to_owned();
    let avatar_signal = map_ref! {
        let surname = participant.surname.signal_cloned(),
        let first_name = participant.first_name.signal_cloned(),
        let avatar_filename = participant.avatar_filename.signal_cloned() =>
            (surname.clone(), first_name.clone(), avatar_filename.clone())
    };
    let display_name = participant.display_name.signal_cloned();
    let likes = map_ref! {
        let submitted = participant.submitted.signal(),
        let count = participant.like_count.signal() =>
            if *submitted { count.to_string() } else { "—".to_owned() }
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
                .child_signal(avatar_signal.map(|(surname, first_name, filename)| {
                    let surname = surname.unwrap_or_default();
                    let first_name = first_name.unwrap_or_default();
                    let avatar = filename.map(|filename| format!("/avatars/{filename}"));
                    if surname.is_empty() && first_name.is_empty() && avatar.is_none() {
                        None
                    } else {
                        Some(avatar_row_dom(&surname, &first_name, avatar))
                    }
                }))
                .child_signal(display_name.map(move |name| {
                    Some(match name.filter(|name| !name.trim().is_empty()) {
                        Some(name) => html!("strong", {.class(styles::adm_item_name()).text(&name)}),
                        None => html!("span", {.class(styles::muted()).text(&format!("Шар №{number}"))}),
                    })
                }))
            }))
        }))
        .child(html!("td", {
            .class(styles::adm_td())
            .class(styles::adm_td_status())
            .child(html!("span", {
                .class_signal(styles::adm_status("submitted"), status_class_submitted)
                .class_signal(styles::adm_status("filling"), status_class_filling)
                .class_signal(styles::adm_status("waiting"), status_class_waiting)
                .class_signal(styles::adm_status("revoked"), status_class_revoked)
                .text_signal(status_label)
            }))
        }))
        .child(html!("td", {
            .class(styles::adm_td())
            .class(styles::adm_td_num())
            .class(styles::adm_td_likes())
            .text_signal(likes)
        }))
        .child(html!("td", {
            .class(styles::adm_td())
            .class(styles::adm_td_actions())
            .child_signal(status_actions.map(move |participant_status| {
                Some(actions_cell(&action_state, participant_status, number, &action_campaign_id))
            }))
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
    let trigger_element = Mutable::new(None::<HtmlElement>);
    let state = state.clone();
    let campaign_id = campaign_id.to_owned();
    let trigger_id = format!("invitation-actions-trigger-{number}");
    let menu_id = format!("invitation-actions-{number}");
    html!("div", {
        .class(styles::adm_row_actions())
        .event(clone!(more_open, trigger_element => move |event: crate::dialog::AppKeyDown| {
            if event.key().as_deref() == Some("Escape") && more_open.get() {
                event.prevent_default();
                more_open.set(false);
                if let Some(trigger) = trigger_element.get_cloned() {
                    let _ = trigger.focus();
                }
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
            .after_inserted(clone!(trigger_element => move |element| {
                trigger_element.set(Some(element));
            }))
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
                let Some(session) = state.authenticated_session() else {
                    return;
                };
                let campaign_id = campaign_id.clone();
                run(&state, move |current| async move {
                    let result = admin_api::reissue(&campaign_id, number, &csrf).await;
                    if !current.is_authenticated_session(&session) {
                        return Ok(None);
                    }
                    let data = result?;
                    let url = invite_url(&data.token);
                    current.admin.invite_url.set(String::new());
                    current.admin.invite_urls.set(vec![InvitationLink {
                        ornament_number: number,
                        url,
                    }]);
                    open_admin_dialog(&current, "admin-links-dialog");
                    current.session_tasks.clone().spawn(async move {
                        refresh_selected(current).await;
                    });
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
                let Some(session) = state.authenticated_session() else {
                    return;
                };
                let campaign_id = campaign_id.clone();
                run(&state, move |current| async move {
                    let result = admin_api::revoke(&campaign_id, number, &csrf).await;
                    if !current.is_authenticated_session(&session) {
                        return Ok(None);
                    }
                    result?;
                    let refresh_state = current.clone();
                    current.session_tasks.clone().spawn(async move {
                        refresh_selected(refresh_state).await;
                    });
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
}

/// Определяет единственный актуальный статус участника с прежним приоритетом состояний.
#[cfg(test)]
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

#[cfg(test)]
mod reminder_tests {
    use super::reminder_text;

    #[test]
    fn reminder_names_the_campaign_or_falls_back() {
        assert!(reminder_text(Some("Отдел продаж")).contains("«Отдел продаж»"));
        assert!(reminder_text(None).contains("«нашей ёлке»"));
    }
}
