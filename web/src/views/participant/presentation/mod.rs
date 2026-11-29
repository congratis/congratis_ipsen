//! Полноэкранная презентация: оболочка `<dialog>`, слайд, контролы, лидерборд.

mod controls;
mod leaderboard;
mod slide;

use crate::prelude::*;
use crate::presentation::{step_next, step_prev};
use crate::state::AppState;
use crate::styles;
use futures_signals::signal::Signal;

pub(super) fn presentation_dialog(state: &AppState) -> impl Signal<Item = Option<Dom>> {
    let state = state.clone();
    state
        .presentation
        .active
        .signal()
        .map(clone!(state => move |active| {
            active.then(|| dialog(&state))
        }))
}

fn dialog(state: &AppState) -> Dom {
    html!("dialog", {
        .class(styles::presentation_overlay())
        .attr("id", "presentation-dialog")
        .attr("data-testid", "presentation-overlay")
        .attr("aria-labelledby", "presentation-title")
        .child(super::scene::presentation_scene(state))
        .child(html!("section", {
            .class(styles::presentation_card())
            .child(controls::tap_zone(true, "Предыдущее поздравление", state, step_prev))
            .child(controls::tap_zone(false, "Следующее поздравление", state, step_next))
            .child_signal(state.presentation.index.signal().map(clone!(state => move |index| {
                Some(slide::slide(&state, index))
            })))
            .child(controls::nav_controls(state))
            .child(controls::audio_controls(state))
            .child(controls::footer_controls(state))
        }))
    })
}
