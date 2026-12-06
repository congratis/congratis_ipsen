//! Админка: управление фазами кампании (Writing → Voting → Presentation).
//!
//! Панель вызывает транзакционный `POST /api/admin/campaigns/{id}/phase/advance`.
//! Состояние запроса и итоговое сообщение живут в `AdminState`: панель пересобирается
//! при каждом обновлении выбранной кампании, а локальные `Mutable` при этом терялись бы.

use crate::api::admin::{self as admin_api, AdvanceError};
use crate::data::{load_campaign_participants, load_campaigns};
use crate::dialog::{
    admin_dialog_signal, close_admin_dialog, open_admin_dialog, remember_dialog_trigger,
};
use crate::models::{CampaignItemState, PhaseNotice, PhaseNoticeKind};
use crate::prelude::*;
use crate::state::AppState;
use crate::styles;
use crate::views::components::{modal, ModalCfg};
use congratis_api_types::campaigns::CampaignPhase;
use gloo_timers::future::TimeoutFuture;
use std::cell::Cell;

/// Если сервер не ответил за это время, кнопка разблокируется и показывается ошибка.
const REQUEST_TIMEOUT_MS: u32 = 20_000;

const STEPS: [(CampaignPhase, &str, &str); 3] = [
    (
        CampaignPhase::Writing,
        "Написание",
        "Участники пишут поздравления",
    ),
    (CampaignPhase::Voting, "Голосование", "Лайки и выбор лучших"),
    (CampaignPhase::Presentation, "Презентация", "Показ итогов"),
];

/// `(отправлено, всего, достаточно ли для голосования)`; отправленных не больше, чем приглашений.
pub(super) fn writing_readiness(submitted: usize, total: usize) -> (usize, usize, bool) {
    let submitted = submitted.min(total);
    (
        submitted,
        total,
        submitted >= congratis_domain::MIN_GREETINGS_FOR_VOTING,
    )
}

fn greetings_word(count: usize) -> &'static str {
    match count {
        1 => "поздравление",
        2..=4 => "поздравления",
        _ => "поздравлений",
    }
}

/// Подпись рядом с кнопкой: «Нужно ещё 2» или «Можно переходить».
fn need_text(submitted: usize) -> String {
    let remaining = congratis_domain::MIN_GREETINGS_FOR_VOTING.saturating_sub(submitted);
    if remaining == 0 {
        "Можно переходить".to_owned()
    } else {
        format!("Нужно ещё {remaining}")
    }
}

fn success_text(phase: CampaignPhase) -> &'static str {
    match phase {
        CampaignPhase::Writing => "Кампания возвращена к написанию.",
        CampaignPhase::Voting => "Голосование открыто.",
        CampaignPhase::Presentation => "Презентация запущена.",
    }
}

/// Сообщение и тон для неудачного перехода. Чистая функция: покрыта тестами.
fn failure_notice(error: &AdvanceError) -> (PhaseNoticeKind, String) {
    match error {
        AdvanceError::PhaseMismatch => (
            PhaseNoticeKind::Warning,
            "Фаза уже изменена. Данные кампании обновлены.".to_owned(),
        ),
        AdvanceError::AlreadyFinal => (
            PhaseNoticeKind::Warning,
            "Кампания уже находится в финальной фазе. Данные обновлены.".to_owned(),
        ),
        AdvanceError::NotEnoughGreetings { required, actual } => (
            PhaseNoticeKind::Warning,
            format!("Недостаточно поздравлений: отправлено {actual} из {required}."),
        ),
        AdvanceError::Other(error) => (PhaseNoticeKind::Error, error.to_string()),
    }
}

/// Нужно ли перечитать кампанию: состояние на сервере известно и могло измениться.
fn should_refresh(error: &AdvanceError) -> bool {
    !matches!(error, AdvanceError::Other(_))
}

fn step_kind(step: CampaignPhase, current: CampaignPhase) -> &'static str {
    if step < current || (current == CampaignPhase::Presentation && step == current) {
        "done"
    } else if step == current {
        "now"
    } else {
        "todo"
    }
}

fn set_notice(state: &AppState, campaign_id: &str, kind: PhaseNoticeKind, text: String) {
    if let Some(campaign) = state.admin.campaign_by_id(campaign_id) {
        campaign.phase_notice.set(Some(PhaseNotice { kind, text }));
    }
}

/// Выполняет переход. Повторные нажатия во время запроса игнорируются;
/// `phase_busy` сбрасывается в любом исходе, в том числе по таймауту.
fn advance(state: &AppState, campaign: &CampaignItemState, dialog_id: Option<String>) {
    if state.admin.phase_busy.lock_ref().is_some() || campaign.phase.get().next().is_none() {
        return;
    }
    let id = campaign.id.clone();
    let expected = campaign.phase.get();
    let Some(session) = state.authenticated_session() else {
        // Do not leave the action permanently busy when the session was ended
        // by a concurrent request. logout() performs the local transition to Anonymous.
        state.admin.phase_busy.set(None);
        if state
            .current_session()
            .is_some_and(|current| current.ended.get().is_some())
        {
            crate::session::logout(state.clone());
        } else {
            set_notice(
                state,
                &id,
                PhaseNoticeKind::Error,
                "Сессия недоступна. Войдите снова.".to_owned(),
            );
        }
        return;
    };
    state.admin.phase_busy.set(Some(id.clone()));
    campaign.phase_notice.set(None);
    let csrf = state.csrf();
    let timeout_session = session.clone();
    let request_session = session.clone();
    let timed_out = Rc::new(Cell::new(false));
    let finished = Rc::new(Cell::new(false));

    // Таймаут — клиентская операция текущей сессии, её можно отменить при logout.
    state.session_tasks.clone().spawn(
        clone!(state, id, timed_out, finished, timeout_session => async move {
            TimeoutFuture::new(REQUEST_TIMEOUT_MS).await;
            if !state
                .current_session()
                .is_some_and(|current| Rc::ptr_eq(&current, &timeout_session))
            {
                return;
            }
            let still_busy = state.admin.phase_busy.get_cloned().as_deref() == Some(id.as_str());
            if !finished.get() && still_busy {
                timed_out.set(true);
                state.admin.phase_busy.set(None);
                set_notice(
                    &state,
                    &id,
                    PhaseNoticeKind::Error,
                    "Сервер не отвечает. Обновите данные кампании и повторите попытку.".to_owned(),
                );
            }
        }),
    );

    // Не привязываем уже отправленный mutation request к session scope:
    // отмена клиентского ожидания не может отменить серверную транзакцию.
    let state = state.clone();
    spawn_local(async move {
        let result = admin_api::advance_phase(&id, expected, &csrf).await;
        finished.set(true);
        // Auth errors end only the exact Session that initiated this mutation.
        match &result {
            Err(AdvanceError::Other(crate::api::ApiError::Unauthorized)) => {
                crate::realtime::presence::mark_session_expired(&state, &request_session);
            }
            Err(AdvanceError::Other(crate::api::ApiError::SessionReplaced)) => {
                crate::realtime::presence::mark_session_ended(&state, &request_session);
            }
            _ => {}
        }
        // Сервер мог завершить запрос уже после logout. Не даём старому ответу
        // менять состояние новой сессии; следующая загрузка получит серверный snapshot.
        if !state.is_authenticated_session(&request_session) {
            if state
                .current_session()
                .is_some_and(|current| Rc::ptr_eq(&current, &request_session))
            {
                state.admin.phase_busy.set(None);
            }
            return;
        }
        if let Some(dialog_id) = &dialog_id {
            close_admin_dialog(&state, dialog_id);
        }
        let refresh = match &result {
            Ok(done) => {
                set_notice(
                    &state,
                    &id,
                    PhaseNoticeKind::Success,
                    success_text(done.phase).to_owned(),
                );
                true
            }
            Err(error) => {
                let (kind, text) = failure_notice(error);
                set_notice(&state, &id, kind, text);
                should_refresh(error)
            }
        };
        if refresh {
            // Follow-up reads are idempotent and cancellable with their Session.
            // Keep the action disabled until both snapshots have been refreshed.
            let refresh_state = state.clone();
            let refresh_session = request_session.clone();
            let refresh_id = id.clone();
            state.session_tasks.clone().spawn(async move {
                load_campaigns(refresh_state.clone()).await;
                if !refresh_state.is_authenticated_session(&refresh_session) {
                    return;
                }
                load_campaign_participants(refresh_state.clone(), &refresh_id).await;
                if !timed_out.get() && refresh_state.is_authenticated_session(&refresh_session) {
                    refresh_state.admin.phase_busy.set(None);
                }
            });
        } else if !timed_out.get() {
            state.admin.phase_busy.set(None);
        }
    });
}

pub(crate) fn phase_panel(state: &AppState, campaign: &CampaignItemState) -> Dom {
    let campaign = campaign.clone();
    html!("section", {
        .class(styles::ph_card())
        .attr("data-testid", "admin-phase-panel")
        .attr_signal("data-phase", campaign.phase.signal().map(|phase| phase.as_str()))
        .child_signal(campaign.phase.signal().map(|phase| Some(stepper(phase))))
        .child_signal(campaign.phase_notice.signal_cloned().map(clone!(campaign => move |notice| {
            notice.map(|notice| notice_dom(&campaign, notice))
        })))
        .child_signal(campaign.phase.signal().map(clone!(state, campaign => move |phase| {
            Some(match phase {
                CampaignPhase::Writing => writing_body(&state, &campaign),
                CampaignPhase::Voting => voting_body(&state, &campaign),
                CampaignPhase::Presentation => presentation_body(),
            })
        })))
    })
}

fn stepper(current: CampaignPhase) -> Dom {
    html!("ol", {
        .class(styles::ph_steps())
        .attr("aria-label", "Фазы кампании")
        .children(STEPS.iter().enumerate().map(|(index, (step, label, sub))| {
            let kind = step_kind(*step, current);
            html!("li", {
                .class(styles::ph_step(kind))
                .apply_if(*step == current, |li| li.attr("aria-current", "step"))
                .attr("data-step-state", kind)
                .child(html!("div", {
                    .class(styles::ph_step_dot(kind))
                    .attr("aria-hidden", "true")
                    .text(&if kind == "done" { "✓".to_owned() } else { (index + 1).to_string() })
                }))
                .child(html!("div", {
                    .child(html!("div", {.class(styles::ph_step_label()).text(label)}))
                    .child(html!("div", {.class(styles::ph_step_sub()).text(sub)}))
                }))
            })
        }))
    })
}

fn notice_dom(campaign: &CampaignItemState, notice: PhaseNotice) -> Dom {
    let campaign = campaign.clone();
    let (tone, role) = match notice.kind {
        PhaseNoticeKind::Success => ("success", "status"),
        PhaseNoticeKind::Warning => ("warning", "alert"),
        PhaseNoticeKind::Error => ("error", "alert"),
    };
    html!("div", {
        .class(styles::ph_notice(tone))
        .attr("role", role)
        .attr("data-testid", "admin-phase-notice")
        .attr("data-tone", tone)
        .child(html!("span", {.style("flex", "1").text(&notice.text)}))
        .child(html!("button", {
            .class(styles::ph_notice_close())
            .attr("type", "button")
            .attr("aria-label", "Скрыть сообщение")
            .text("×")
            .event(clone!(campaign => move |_: events::Click| {
                campaign.phase_notice.set(None);
            }))
        }))
    })
}

fn busy_signal(state: &AppState) -> impl futures_signals::signal::Signal<Item = bool> {
    state.admin.phase_busy.signal_ref(|busy| busy.is_some())
}

fn writing_body(state: &AppState, campaign: &CampaignItemState) -> Dom {
    let campaign = campaign.clone();
    let submitted = campaign.submitted_count.signal();
    let total = campaign.participant_count.signal();
    let ready = map_ref! {
        let submitted = submitted,
        let total = total =>
            writing_readiness(*submitted, *total).2
    };
    let min = congratis_domain::MIN_GREETINGS_FOR_VOTING;
    let ready_class = map_ref! {
        let submitted = campaign.submitted_count.signal(),
        let total = campaign.participant_count.signal() =>
            writing_readiness(*submitted, *total).2
    };
    let percent = map_ref! {
        let submitted = campaign.submitted_count.signal(),
        let total = campaign.participant_count.signal() =>
            writing_readiness(*submitted, *total).0.min(min).saturating_mul(100).checked_div(min).unwrap_or(0)
    };
    let readiness = map_ref! {
        let submitted = campaign.submitted_count.signal(),
        let total = campaign.participant_count.signal() =>
            if (*submitted).min(*total) >= min {
                format!("Минимум для голосования достигнут: {min} {}.", greetings_word(min))
            } else {
                format!("Для перехода к голосованию нужно минимум {min} {}.", greetings_word(min))
            }
    };
    let summary = map_ref! {
        let submitted = campaign.submitted_count.signal(),
        let total = campaign.participant_count.signal(),
        let readiness = readiness =>
            format!("Отправлено поздравлений: {} из {}. {}", (*submitted).min(*total), total, readiness)
    };
    html!("div", {
        .class(styles::ph_body())
        .attr("data-testid", "admin-writing-phase-panel")
        .child(html!("div", {
            .child(html!("h2", {.class(styles::ph_title()).text("Сбор поздравлений")}))
            .child(html!("p", {
                .class(styles::ph_text())
                .style("margin-top", "6px")
                .text_signal(summary)
            }))
        }))
        .child(html!("div", {
            .class(styles::ph_track())
            .attr("role", "progressbar")
            .attr("aria-label", "Прогресс до голосования")
            .attr("aria-valuemin", "0")
            .attr("aria-valuemax", &min.to_string())
            .attr_signal("aria-valuenow", map_ref! {
                let submitted = campaign.submitted_count.signal(),
                let total = campaign.participant_count.signal() =>
                    (*submitted).min(*total).min(min).to_string()
            })
            .child(html!("div", {
                .class(styles::ph_fill())
                .style_signal("width", percent.map(|value| format!("{value}%")))
            }))
        }))
        .child(html!("div", {
            .class(styles::ph_row())
            .child(html!("button", {
                .class(styles::ph_primary())
                .attr("type", "button")
                .attr("data-testid", "admin-advance-to-voting")
                .prop_signal("disabled", map_ref! {
                    let busy = busy_signal(state),
                    let ready = ready => *busy || !*ready
                })
                .attr_signal("aria-busy", busy_signal(state).map(|busy| busy.then_some("true")))
                .text_signal(busy_signal(state).map(|busy| if busy { "Переходим…" } else { "Перейти к голосованию" }))
                .event(clone!(state, campaign => move |_: events::Click| advance(&state, &campaign, None)))
            }))
            .child(html!("span", {
                .style("font-size", "14px")
                .style("font-weight", "600")
                .style_signal("color", ready_class.map(|ready| if ready { "#1F6B45" } else { "#7A5400" }))
                .attr("role", "status")
                .attr("data-testid", "admin-writing-readiness")
                .text_signal(map_ref! {
                    let submitted = campaign.submitted_count.signal(),
                    let total = campaign.participant_count.signal() =>
                        need_text((*submitted).min(*total))
                })
            }))
        }))
        .child(html!("p", {
            .class(styles::ph_hint())
            .text("Переход необратим: неиспользованные приглашения будут отключены.")
        }))
    })
}

fn voting_body(state: &AppState, campaign: &CampaignItemState) -> Dom {
    let state = (*state).clone();
    let campaign = campaign.clone();
    let dialog_id = format!("phase-confirm-{}", campaign.id);
    let title_id = format!("{dialog_id}-title");
    html!("div", {
        .class(styles::ph_body())
        .attr("data-testid", "admin-phase-voting-actions")
        .child(html!("div", {
            .child(html!("h2", {.class(styles::ph_title()).text("Голосование идёт")}))
            .child(html!("p", {
                .class(styles::ph_text())
                .style("margin-top", "6px")
                .text("Участники ставят лайки. Когда будете готовы, перейдите к презентации итогов.")
            }))
        }))
        .child(html!("div", {
            .class(styles::ph_row())
            .child(html!("button", {
                .class(styles::ph_primary())
                .attr("type", "button")
                .attr("data-testid", "admin-advance-to-presentation")
                .prop_signal("disabled", busy_signal(&state))
                .text("Перейти к презентации")
                .event(clone!(state, dialog_id => move |event: events::Click| {
                    if state.admin.phase_busy.lock_ref().is_some() { return; }
                    remember_dialog_trigger(&state, &event);
                    open_admin_dialog(&state, dialog_id.clone());
                }))
            }))
            .child(html!("span", {.class(styles::ph_hint()).text("Потребуется подтверждение")}))
        }))
        .child_signal(admin_dialog_signal(&state, dialog_id.clone(), clone!(state, campaign, dialog_id, title_id => move || confirm_dialog(&state, &campaign, &dialog_id, &title_id))))
    })
}

fn confirm_dialog(
    state: &AppState,
    campaign: &CampaignItemState,
    dialog_id: &str,
    title_id: &str,
) -> Dom {
    let dialog_owned = dialog_id.to_owned();
    let cancel = clone!(state, dialog_owned => move || {
        if state.admin.phase_busy.lock_ref().is_none() {
            close_admin_dialog(&state, &dialog_owned);
        }
    });
    modal(
        ModalCfg {
            id: dialog_id,
            title_id,
            close_label: Some("Закрыть подтверждение"),
            on_close: Some(Box::new(cancel.clone())),
            on_removed: Some(Box::new(clone!(state => move || {
                crate::dialog::restore_dialog_focus(&state);
            }))),
            block_escape: false,
        },
        |close_button| {
            html!("section", {
                .class(styles::ph_dialog_box())
                .children(close_button)
                .child(html!("h2", {
                    .class(styles::ph_title())
                    .attr("id", title_id)
                    .text("Перейти к презентации?")
                }))
                .child(html!("p", {
                    .class(styles::ph_text())
                    .text("Голосование будет закрыто, лайки больше нельзя будет менять. Вернуться назад не получится.")
                }))
                .child(html!("div", {
                    .class(styles::ph_dialog_actions())
                    .child(html!("button", {
                        .class(styles::ph_secondary())
                        .attr("type", "button")
                        .prop_signal("disabled", busy_signal(state))
                        .text("Отмена")
                        .event(move |_: events::Click| cancel())
                    }))
                    .child(html!("button", {
                        .class(styles::ph_primary())
                        .attr("type", "button")
                        .attr("data-testid", "admin-confirm-presentation")
                        .prop_signal("disabled", busy_signal(state))
                        .text_signal(busy_signal(state).map(|busy| if busy { "Переходим…" } else { "Перейти" }))
                        .event(clone!(state, campaign, dialog_owned => move |_: events::Click| {
                            advance(&state, &campaign, Some(dialog_owned.clone()));
                        }))
                    }))
                }))
            })
        },
    )
}

fn presentation_body() -> Dom {
    html!("div", {
        .class(styles::ph_body())
        .attr("data-testid", "admin-phase-presentation-done")
        .child(html!("div", {
            .class(styles::ph_row())
            .child(html!("div", {
                .class(styles::ph_done_mark())
                .attr("aria-hidden", "true")
                .text("✓")
            }))
            .child(html!("div", {
                .child(html!("h2", {.class(styles::ph_title()).text("Кампания завершена")}))
                .child(html!("p", {
                    .class(styles::ph_text())
                    .style("margin-top", "4px")
                    .text("Все фазы пройдены, дальнейших переходов нет.")
                }))
            }))
        }))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::ApiError;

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

    #[test]
    fn need_text_counts_down_to_ready() {
        assert_eq!(need_text(0), "Нужно ещё 3");
        assert_eq!(need_text(1), "Нужно ещё 2");
        assert_eq!(need_text(2), "Нужно ещё 1");
        assert_eq!(need_text(3), "Можно переходить");
        assert_eq!(need_text(9), "Можно переходить");
    }

    #[test]
    fn phase_mismatch_is_a_warning_and_refreshes() {
        let (kind, text) = failure_notice(&AdvanceError::PhaseMismatch);
        assert_eq!(kind, PhaseNoticeKind::Warning);
        assert!(text.starts_with("Фаза уже изменена"));
        assert!(should_refresh(&AdvanceError::PhaseMismatch));
    }

    #[test]
    fn not_enough_greetings_shows_actual_count() {
        let error = AdvanceError::NotEnoughGreetings {
            required: 3,
            actual: 2,
        };
        let (kind, text) = failure_notice(&error);
        assert_eq!(kind, PhaseNoticeKind::Warning);
        assert_eq!(text, "Недостаточно поздравлений: отправлено 2 из 3.");
        assert!(should_refresh(&error));
    }

    #[test]
    fn other_errors_are_errors_without_refresh() {
        let error = AdvanceError::Other(ApiError::Network);
        let (kind, text) = failure_notice(&error);
        assert_eq!(kind, PhaseNoticeKind::Error);
        assert_eq!(text, ApiError::Network.to_string());
        assert!(!should_refresh(&error));
    }

    #[test]
    fn step_kinds_follow_current_phase() {
        use CampaignPhase::*;
        assert_eq!(step_kind(Writing, Writing), "now");
        assert_eq!(step_kind(Voting, Writing), "todo");
        assert_eq!(step_kind(Writing, Voting), "done");
        assert_eq!(step_kind(Voting, Voting), "now");
        assert_eq!(step_kind(Presentation, Presentation), "done");
    }
}
