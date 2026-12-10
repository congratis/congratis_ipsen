//! Нижняя панель действий участника.

use super::own_ornament;
use crate::dialog::remember_dialog_trigger;
use crate::icons::{icon, Icon};
use crate::models::own_greeting_slot;
use crate::prelude::*;
use crate::presentation::start_presentation;
use crate::state::{ActiveDialog, AppState};
use crate::styles;
use crate::views::submission_form::show_form;

pub(super) fn cta_panel(state: &AppState, user: &User) -> Dom {
    let state = state.clone();
    let own = own_ornament(user);
    html!("section", {
        .class(styles::cta_panel())
        .attr("aria-label", "Основные действия")
        .apply_if(own.is_some(), |b| b.child(html!("button", {
            .attr("type", "button")
            .class(styles::cta_primary())
            .text("Моё поздравление")
            .event(clone!(state => move |event: events::Click| {
                if let Some(own) = own {
                    let slot = own_greeting_slot(&state.greetings.lock_ref(), own);
                    if let Some(slot) = slot {
                        remember_dialog_trigger(&state, &event);
                        state.active_dialog.set(Some(ActiveDialog::Greeting(slot)));
                    } else {
                        remember_dialog_trigger(&state, &event);
                        show_form(state.clone());
                    }
                }
            }))
        })))
        .child(html!("button", {
            .attr("type", "button")
            .class(styles::cta_secondary())
            .child(icon(Icon::Play))
            .child(html!("span", {
                .text("Презентация")
            }))
            .event(clone!(state => move |event: events::Click| {
                remember_dialog_trigger(&state, &event);
                start_presentation(state.clone());
            }))
        }))
    })
}
