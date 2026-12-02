//! Заголовок выбранной кампании и сводные показатели.

use crate::data::{load_campaign_participants, load_campaigns};
use crate::dialog::restore_dialog_focus;
use crate::models::{CampaignAdminItem, CampaignStats};
use crate::prelude::*;
use crate::state::AppState;
use crate::styles;
use crate::views::components::remote_list_with_loading;

use congratis_api_types::campaigns::CampaignPhase;

pub(crate) fn campaign_detail(state: &AppState, campaign: &CampaignAdminItem) -> Dom {
    let campaign_id = campaign.id.clone();
    let title = campaign.name.clone();
    let participants_state = state.clone();
    let system = campaign.id == congratis_domain::LEGACY_CAMPAIGN_ID;
    let phase = campaign.phase;
    html!("section", {
        .attr("data-phase", campaign.phase.as_str())
        .class(styles::adm_detail())
        .child(html!("div", {
            .class(styles::adm_detail_header())
            .child(html!("div", {
                .child(html!("div", {.class(styles::eyebrow()).text("CAMPAIGN OVERVIEW")}))
                .child(html!("h1", {
                    .class(styles::adm_detail_title())
                    .attr("id", "campaign-detail-title")
                    .attr("tabindex", "-1")
                    .text(&title)
                }))
                .child(html!("p", {
                    .class(styles::adm_detail_subtitle())
                    .text(&format!("{} · {} шаров", if system { "Системная кампания" } else { "Кампания" }, campaign.participant_count))
                }))
            }))
            .child(html!("div", {
                .class(styles::adm_detail_actions())
                .child(html!("button", {
                    .class(styles::adm_header_button())
                    .attr("type", "button")
                    .attr("aria-label", "Назад к кампаниям")
                    .text("‹ Кампании")
                    .event(clone!(participants_state => move |_: events::Click| {
                        participants_state.admin.selected_campaign.set(None);
                        participants_state.admin.campaign_participants.set(crate::state::Remote::Loading);
                        restore_dialog_focus(&participants_state);
                    }))
                }))
                .child(open_tree_button(system))
                .apply_if(phase == CampaignPhase::Writing, |builder| {
                    builder.child(html!("button", {
                        .class(styles::adm_unavailable_button())
                        .attr("type", "button")
                        .attr("disabled", "")
                        .attr("title", "Одноразовые токены после выпуска не восстанавливаются: сервер хранит только их хеши.")
                        .text("Скачать ссылки CSV")
                    }))
                })
                .apply_if(phase == CampaignPhase::Presentation, |builder| {
                    builder.child(html!("button", {
                        .class(styles::adm_unavailable_button())
                        .attr("type", "button")
                        .attr("disabled", "")
                        .attr("title", "Презентация именованной кампании от лица администратора пока не поддерживается.")
                        .text("Запустить презентацию")
                    }))
                })
                .child(html!("button", {
                    .class(styles::adm_header_button())
                    .text("Обновить")
                    .event(clone!(participants_state, campaign_id, phase => move |_: events::Click| {
                        let current = participants_state.clone();
                        let id = campaign_id.clone();
                        spawn_local(async move {
                            if phase != CampaignPhase::Voting {
                                load_campaign_participants(current.clone(), &id).await;
                            }
                            load_campaigns(current).await;
                        });
                    }))
                }))

            }))
        }))
        .child(phase_panel(
            campaign.phase,
            campaign.submitted_count,
            campaign.participant_count,
        ))
        .child(html!("div", {
            .class(styles::adm_kpis())
            .child(kpi("Поздравления", &format!("{} / {}", campaign.submitted_count, campaign.participant_count)))
            .apply_if(campaign.phase == CampaignPhase::Writing, |builder| {
                builder.child_signal(remote_list_with_loading(
                    state.admin.campaign_participants.signal_cloned(),
                    || kpi("Открыли ссылку", "—"),
                    || kpi("Открыли ссылку", "0"),
                    |items| {
                        let stats = CampaignStats::from(items.as_slice());
                        kpi("Открыли ссылку", &stats.activated.to_string())
                    },
                ))
            })

        }))
    })
}

fn writing_readiness(submitted: usize, total: usize) -> (usize, usize, bool) {
    let submitted = submitted.min(total);
    (submitted, total, submitted >= congratis_domain::MIN_GREETINGS_FOR_VOTING)
}

fn phase_panel(phase: CampaignPhase, submitted: usize, total: usize) -> Dom {
    match phase {
        CampaignPhase::Writing => writing_phase_panel(submitted, total),
        CampaignPhase::Voting => voting_phase_panel(submitted, total),
        CampaignPhase::Presentation => presentation_phase_panel(submitted, total),
    }
}

fn voting_phase_panel(submitted: usize, total: usize) -> Dom {
    html!("section", {
        .class(styles::adm_kpi())
        .attr("data-testid", "admin-voting-phase-summary")
        .attr("data-phase", "voting")
        .style("display", "grid")
        .style("gap", "10px")
        .style("margin-bottom", "18px")
        .style("padding", "18px")
        .style("text-align", "left")
        .child(html!("div", {.class(styles::eyebrow()).text(CampaignPhase::Voting.stage_label())}))
        .child(html!("h2", {.style("margin", "0").text("Идёт анонимное голосование")}))
        .child(html!("p", {
            .class(styles::muted())
            .style("margin", "0")
            .text(&format!("В голосовании участвуют {} поздравлений.", submitted.min(total)))
        }))
        .child(html!("p", {
            .class(styles::muted())
            .style("margin", "0")
            .text("Имена, список участников и распределение лайков не доступны администратору — это сохраняет анонимность.")
        }))
    })
}

fn presentation_phase_panel(submitted: usize, total: usize) -> Dom {
    html!("section", {
        .class(styles::adm_kpi())
        .attr("data-testid", "admin-presentation-phase-summary")
        .attr("data-phase", "presentation")
        .style("display", "grid")
        .style("gap", "10px")
        .style("margin-bottom", "18px")
        .style("padding", "18px")
        .style("text-align", "left")
        .child(html!("div", {.class(styles::eyebrow()).text(CampaignPhase::Presentation.stage_label())}))
        .child(html!("h2", {.style("margin", "0").text("Презентация итогов")}))
        .child(html!("p", {
            .class(styles::muted())
            .style("margin", "0")
            .text(&format!("В кампании отправлено поздравлений: {} из {}.", submitted.min(total), total))
        }))
        .child(html!("p", {
            .class(styles::muted())
            .style("margin", "0")
            .text("Административный API итогового рейтинга пока отсутствует; отображение результатов не подменяется неполными данными.")
        }))
    })
}

fn writing_phase_panel(submitted: usize, total: usize) -> Dom {
    let (submitted, total, ready) = writing_readiness(submitted, total);
    let percent = submitted
        .saturating_mul(100)
        .checked_div(total)
        .unwrap_or(0)
        .min(100);
    let remaining = congratis_domain::MIN_GREETINGS_FOR_VOTING.saturating_sub(submitted);
    let remaining_word = match remaining {
        1 => "поздравление",
        2..=4 => "поздравления",
        _ => "поздравлений",
    };
    let readiness_text = if ready {
        format!(
            "Минимум для перехода к голосованию достигнут: {} поздравления.",
            congratis_domain::MIN_GREETINGS_FOR_VOTING
        )
    } else {
        format!(
            "Для перехода к голосованию нужно ещё {remaining} {remaining_word} (минимум — {}).",
            congratis_domain::MIN_GREETINGS_FOR_VOTING
        )
    };
    let readiness_color = if ready { "#bfe0c5" } else { "#f2d98f" };
    html!("section", {
        .class(styles::adm_kpi())
        .attr("data-testid", "admin-writing-phase-panel")
        .attr("data-phase", "writing")
        .style("display", "grid")
        .style("gap", "10px")
        .style("margin-bottom", "18px")
        .style("padding", "18px")
        .style("text-align", "left")
        .child(html!("div", {
            .class(styles::eyebrow())
            .text(CampaignPhase::Writing.stage_label())
        }))
        .child(html!("h2", {
            .style("margin", "0")
            .style("font-size", "18px")
            .text("Сбор поздравлений")
        }))
        .child(html!("p", {
            .class(styles::muted())
            .style("margin", "0")
            .text(&format!("Отправлено поздравлений: {submitted} из {total}"))
        }))
        .child(html!("div", {
            .attr("role", "progressbar")
            .attr("aria-label", "Прогресс сбора поздравлений")
            .attr("aria-valuemin", "0")
            .attr("aria-valuemax", &total.to_string())
            .attr("aria-valuenow", &submitted.to_string())
            .style("height", "8px")
            .style("overflow", "hidden")
            .style("border-radius", "99px")
            .style("background", "rgba(255,255,255,.12)")
            .child(html!("div", {
                .style("height", "100%")
                .style("border-radius", "99px")
                .style("background", "linear-gradient(90deg,#b98a3c,#f0d58d)")
                .style("transition", "width .25s ease")
                .style("width", &format!("{percent}%"))
            }))
        }))
        .child(html!("p", {
            .style("margin", "0")
            .style("font-size", "13px")
            .style("color", readiness_color)
            .attr("role", "status")
            .attr("data-testid", "admin-writing-readiness")
            .text(&readiness_text)
        }))
        .child(html!("p", {
            .class(styles::muted())
            .style("margin", "0")
            .style("font-size", "12px")
            .text("Переход в голосование необратим: неиспользованные приглашения будут отключены.")
        }))
    })
}

#[cfg(test)]
mod writing_readiness_tests {
    use super::writing_readiness;

    #[test]
    fn writing_phase_requires_three_submitted_greetings() {
        assert_eq!(writing_readiness(0, 12), (0, 12, false));
        assert_eq!(writing_readiness(2, 12), (2, 12, false));
        assert_eq!(writing_readiness(3, 12), (3, 12, true));
    }

    #[test]
    fn writing_progress_never_exceeds_campaign_size() {
        assert_eq!(writing_readiness(8, 5), (5, 5, true));
        assert_eq!(writing_readiness(0, 0), (0, 0, false));
    }
}

fn kpi(label: &'static str, value: &str) -> Dom {
    html!("article", {
        .class(styles::adm_kpi())
        .child(html!("span", {
            .class(styles::adm_kpi_label())
            .text(label)
        }))
        .child(html!("strong", {
            .class(styles::adm_kpi_value())
            .text(value)
        }))
    })
}

/// Системную ёлку администратор открывает обычным маршрутом `/`; именованные — пока нет (API дерева).
fn open_tree_button(system: bool) -> Dom {
    if system {
        html!("button", {
            .class(styles::adm_header_button())
            .attr("type", "button")
            .text("Открыть ёлку")
            .event(|_: events::Click| routing::go_to_url("/"))
        })
    } else {
        html!("button", {
            .class(styles::adm_unavailable_button())
            .attr("type", "button")
            .attr("disabled", "")
            .attr("title", "Администратор пока не может открыть именованную кампанию: API дерева использует только системную кампанию.")
            .text("Открыть ёлку")
        })
    }
}
