//! Заголовок выбранной кампании и сводные показатели.

use crate::data::{load_campaign_participants, load_campaigns};
use crate::models::{CampaignAdminItem, CampaignStats};
use crate::prelude::*;
use crate::state::AppState;
use crate::styles;
use crate::views::components::remote_list_with_loading;

pub(crate) fn campaign_detail(state: &AppState, campaign: &CampaignAdminItem) -> Dom {
    let campaign_id = campaign.id.clone();
    let title = campaign.name.clone();
    let participants_state = state.clone();
    let system = campaign.id == congratis_domain::LEGACY_CAMPAIGN_ID;
    html!("section", {
        .class(styles::adm_detail())
        .child(html!("div", {
            .class(styles::adm_detail_header())
            .child(html!("div", {
                .child(html!("div", {.class(styles::eyebrow()).text("CAMPAIGN OVERVIEW")}))
                .child(html!("h1", {
                    .style("font-size", "clamp(26px,3vw,34px)")
                    .style("margin", "8px 0 4px")
                    .text(&title)
                }))
                .child(html!("p", {
                    .style("margin", "0")
                    .style("color", "var(--muted)")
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
                        participants_state.admin.campaign_participants.set(None);
                    }))
                }))
                .child(open_tree_button(system))
                .child(html!("button", {
                    .class(styles::adm_unavailable_button())
                    .attr("type", "button")
                    .attr("disabled", "")
                    .attr("title", "Одноразовые токены после выпуска не восстанавливаются: сервер хранит только их хеши.")
                    .text("Скачать ссылки CSV")
                }))
                .child(html!("button", {
                    .class(styles::adm_unavailable_button())
                    .attr("type", "button")
                    .attr("disabled", "")
                    .attr("title", "Презентация именованной кампании от лица администратора пока не поддерживается.")
                    .text("Запустить презентацию")
                }))
                .child(html!("button", {
                    .class(styles::adm_header_button())
                    .text("Обновить")
                    .event(clone!(participants_state, campaign_id => move |_: events::Click| {
                        let current = participants_state.clone();
                        let id = campaign_id.clone();
                        spawn_local(async move {
                            load_campaign_participants(current.clone(), &id).await;
                            load_campaigns(current).await;
                        });
                    }))
                }))

            }))
        }))
        .child(html!("div", {
            .class(styles::adm_kpis())
            .child(kpi("Поздравления", &format!("{} / {}", campaign.submitted_count, campaign.participant_count)))
            .child_signal(remote_list_with_loading(
                state.admin.campaign_participants.signal_cloned(),
                || kpi("Открыли ссылку", "—"),
                || kpi("Открыли ссылку", "0"),
                |items| {
                    let stats = CampaignStats::from(items.as_slice());
                    kpi("Открыли ссылку", &stats.activated.to_string())
                },
            ))
            .child(kpi("Онлайн", &campaign.online_count.to_string()))
            .child_signal(remote_list_with_loading(
                state.admin.campaign_participants.signal_cloned(),
                || kpi("Всего лайков", "—"),
                || kpi("Всего лайков", "0"),
                |items| {
                    let stats = CampaignStats::from(items.as_slice());
                    kpi("Всего лайков", &stats.likes.to_string())
                },
            ))
        }))
    })
}

fn kpi(label: &'static str, value: &str) -> Dom {
    html!("article", {
        .class(styles::adm_kpi())
        .child(html!("span", {
            .style("color", "var(--muted)")
            .style("font-size", "12px")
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
