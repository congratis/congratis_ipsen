//! Нижняя панель действий участника.

use super::own_ornament;
use crate::dialog::{open_dialog, remember_dialog_trigger};
use crate::prelude::*;
use crate::presentation::start_presentation;
use crate::state::AppState;
use crate::views::submission_form::show_form;

pub(super) fn cta_panel(state: &AppState, user: &User) -> Dom {
    let state = state.clone();
    let own = own_ornament(user);
    html!("section", {
        .style("display", "flex")
        .style("gap", "10px")
        .style("width", "100%")
        .style("margin", "22px 0 10px")
        .style("padding", "14px")
        .style("border", "1px solid var(--line)")
        .style("border-radius", "18px")
        .style("background", "#071e19b8")
        .style("flex-wrap", "wrap")
        .attr("aria-label", "Основные действия")
        .apply_if(own.is_some(), |b| b.child(html!("button", {
            .attr("type", "button")
            .style("flex", "1 1 160px")
            .style("min-height", "46px")
            .style("padding", "11px 16px")
            .style("border", "1px solid var(--gold)")
            .style("border-radius", "999px")
            .style("background", "linear-gradient(120deg,#f0d58d,var(--gold-2))")
            .style("color", "var(--ink)")
            .style("font-weight", "700")
            .text_signal(state.greetings.signal_ref({
                let own = own.unwrap_or_default();
                move |items| if items.iter().any(|g| g.ornament_number == own) { "Моё поздравление" } else { "Моё поздравление" }
            }))
            .event(clone!(state => move |event: events::Click| {
                if let Some(number) = own {
                    if let Some(greeting) = state.greetings.lock_ref().iter().find(|item| item.ornament_number == number).cloned() {
                        remember_dialog_trigger(&state, &event);
                        state.selected.set(Some(greeting));
                        open_dialog("greeting-dialog");
                    } else {
                        show_form(state.clone());
                    }
                }
            }))
        })))
        .child(html!("button", {
            .attr("type", "button")
            .style("flex", "1 1 160px")
            .style("min-height", "46px")
            .style("padding", "11px 16px")
            .style("border", "1px solid #f8e9c4aa")
            .style("border-radius", "999px")
            .style("background", "transparent")
            .style("color", "var(--cream)")
            .style("font-weight", "700")
            .text("▶ Презентация")
            .event(clone!(state => move |event: events::Click| {
                remember_dialog_trigger(&state, &event);
                start_presentation(state.clone());
                open_dialog("presentation-dialog");
            }))
        }))
    })
}
