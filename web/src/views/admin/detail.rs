//! Заголовок выбранной кампании и сводные показатели.

use crate::data::{load_campaign_participants, load_campaigns};
use crate::dialog::restore_dialog_focus;
use crate::models::{campaign_stats_signal, CampaignAdminItem};
use crate::prelude::*;
use crate::state::AppState;
use crate::styles;
use crate::views::admin::phase_panel::phase_panel;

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
                    .after_inserted(clone!(state => move |element| {
                        if state.admin.focus_campaign_title.get() {
                            state.admin.focus_campaign_title.set(false);
                            let _ = element.focus();
                        }
                    }))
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
                        participants_state.admin.campaign_participants.lock_mut().clear();
                        participants_state.admin.campaign_participants_for.set(String::new());
                        participants_state.admin.campaign_participants_status.set(crate::state::Remote::Loading);
                        restore_dialog_focus(&participants_state);
                    }))
                }))
                .child(open_tree_button(system))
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
                        participants_state.session_tasks.clone().spawn(async move {
                            if phase != CampaignPhase::Voting {
                                load_campaign_participants(current.clone(), &id).await;
                            }
                            load_campaigns(current).await;
                        });
                    }))
                }))

            }))
        }))
        .child(phase_panel(state, campaign))
        .apply_if(phase == CampaignPhase::Writing, |builder| {
            builder.child(html!("div", {
                .class(styles::adm_kpis())
                .child(kpi("Поздравления", &format!("{} / {}", campaign.submitted_count, campaign.participant_count)))
                .child_signal(state.admin.campaign_participants_status.signal_cloned().map(|remote| {
                    match remote {
                        crate::state::Remote::Loading => Some(kpi("Открыли ссылку", "—")),
                        crate::state::Remote::Failed(_) => Some(kpi("Открыли ссылку", "—")),
                        crate::state::Remote::Ready { .. } => None,
                    }
                }))
                .child_signal(campaign_stats_signal(&state.admin.campaign_participants).map(
                    |stats| Some(kpi("Открыли ссылку", &stats.activated.to_string())),
                ))
            }))
        })
    })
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
