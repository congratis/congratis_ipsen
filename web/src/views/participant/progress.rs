//! Прогресс публикаций (candy-track) и кнопка Play.

use crate::dialog::{remember_dialog_trigger, schedule_dialog_focus};
use crate::prelude::*;
use crate::presentation::start_presentation;
use crate::state::AppState;
use crate::styles;

pub(super) fn progress(state: &AppState) -> Dom {
    let counts = map_ref! {
        let total = state.campaign_count.signal(),
        let submitted = state.submitted_count.signal() => (*total, *submitted)
    };
    html!("div", {
        .class(styles::tree_progress())
        .child_signal(counts.map(clone!(state => move |(total, submitted)| {
            Some(progress_content(&state, total, submitted))
        })))
    })
}

fn progress_content(state: &AppState, total: usize, submitted: usize) -> Dom {
    let safe_submitted = submitted.min(total);
    let percent = if total == 0 { 0.0 } else { safe_submitted as f64 / total as f64 * 100.0 };
    html!("div", {
        .class(styles::progress_content())
        .child(html!("div", {
            .class(styles::candy_track())
            .attr("role", "progressbar")
            .attr("aria-label", "Опубликованные поздравления")
            .attr("aria-valuemin", "0")
            .attr("aria-valuemax", &total.to_string())
            .attr("aria-valuenow", &safe_submitted.to_string())
            .child(html!("div", {
                .class(styles::candy_fill())
                .style("width", &format!("{percent:.2}%"))
            }))
        }))
        .child(html!("span", {
            .class(styles::progress_count())
            .text(&format!("{safe_submitted} / {total}"))
        }))
        .child(html!("button", {
            .class(styles::presentation_launch())
            .attr("type", "button")
            .text("▶ Play")
            .event(clone!(state => move |event: events::Click| {
                remember_dialog_trigger(&state, &event);
                start_presentation(state.clone());
                schedule_dialog_focus("presentation-dialog");
            }))
        }))
    })
}
