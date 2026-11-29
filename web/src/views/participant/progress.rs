//! Прогресс публикаций: кольцо с числом и кнопка Play.

use crate::dialog::{open_dialog, remember_dialog_trigger};
use crate::prelude::*;
use crate::presentation::start_presentation;
use crate::state::AppState;
use crate::styles;
use dominator::svg;

const RING_RADIUS: f64 = 18.0;

pub(super) fn progress(state: &AppState) -> Dom {
    let counts = map_ref! {
        let total = state.campaign_count.signal(),
        let submitted = state.submitted_count.signal() => (*total, *submitted)
    };
    html!("div", {
        .class(styles::scene_overlay_prog())
        .child_signal(counts.map(clone!(state => move |(total, submitted)| {
            Some(progress_content(&state, total, submitted))
        })))
    })
}

/// Доля заполненных шаров, 0.0..=1.0 (с защитой от `submitted > total` и `total == 0`).
pub(super) fn fraction(total: usize, submitted: usize) -> f64 {
    if total == 0 {
        0.0
    } else {
        submitted.min(total) as f64 / total as f64
    }
}

fn ring(fraction: f64) -> Dom {
    let circumference = 2.0 * std::f64::consts::PI * RING_RADIUS;
    let dash = format!("{:.2} 999", circumference * fraction);
    svg!("svg", {
        .attr("width", "46")
        .attr("height", "46")
        .attr("viewBox", "0 0 46 46")
        .attr("aria-hidden", "true")
        .children(&mut [
            svg!("circle", {
                .attr("cx", "23").attr("cy", "23").attr("r", "18")
                .attr("fill", "none").attr("stroke", "#ffffff30").attr("stroke-width", "5")
            }),
            svg!("circle", {
                .attr("cx", "23").attr("cy", "23").attr("r", "18")
                .attr("fill", "none").attr("stroke", "#e8c77b").attr("stroke-width", "5")
                .attr("stroke-linecap", "round")
                .attr("stroke-dasharray", &dash)
                .attr("transform", "rotate(-90 23 23)")
            }),
        ])
    })
}

fn progress_content(state: &AppState, total: usize, submitted: usize) -> Dom {
    let safe_submitted = submitted.min(total);
    html!("div", {
        .style("display", "contents")
        .child(html!("div", {
            .class(styles::ring_chip())
            .attr("role", "progressbar")
            .attr("aria-label", "Опубликованные поздравления")
            .attr("aria-valuemin", "0")
            .attr("aria-valuemax", &total.to_string())
            .attr("aria-valuenow", &safe_submitted.to_string())
            .child(ring(fraction(total, submitted)))
            .child(html!("span", {
                .child(html!("b", {
                    .class(styles::ring_text_main())
                    .attr("data-testid", "progress-count")
                    .text(&format!("{safe_submitted} из {total}"))
                }))
                .child(html!("small", {
                    .class(styles::ring_text_sub())
                    .text("игрушек заполнено")
                }))
            }))
        }))
        .child(html!("button", {
            .class(styles::presentation_launch())
            .attr("type", "button")
            .text("▶ Play")
            .event(clone!(state => move |event: events::Click| {
                remember_dialog_trigger(&state, &event);
                start_presentation(state.clone());
                open_dialog("presentation-dialog");
            }))
        }))
    })
}

#[cfg(test)]
mod tests {
    use super::fraction;

    #[test]
    fn fraction_is_clamped() {
        assert_eq!(fraction(0, 5), 0.0);
        assert_eq!(fraction(20, 5), 0.25);
        assert_eq!(fraction(20, 99), 1.0);
    }
}
