//! Нижняя панель действий участника.

use super::{intent, own_ornament};
use crate::dialog::remember_dialog_trigger;
use crate::icons::{icon, Icon};
use crate::ids::RosterSlot;
use crate::models::own_greeting_slot_signal;
use crate::prelude::*;
use crate::presentation::start_presentation;
use crate::state::AppState;
use crate::styles;
use crate::views::tree_rules::{click_intent, phase_of, ClickFacts, ClickIntent};

pub(super) fn cta_panel(state: &AppState, user: &User) -> Dom {
    let state = state.clone();
    let own = own_ornament(user);
    html!("section", {
        .class(styles::cta_panel())
        .attr("aria-label", "Основные действия")
        .children(own.map(|own| my_greeting_button(&state, own)))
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

/// Кнопка — тот же клик по своему шару: решение принимает `click_intent`.
fn my_greeting_button(state: &AppState, own: RosterSlot) -> Dom {
    let intent_signal = map_ref! {
        let phase = state.greetings_projection.signal_ref(phase_of),
        let greeting = own_greeting_slot_signal(&state.greetings, own) =>
            click_intent(ClickFacts {
                phase: *phase,
                mine: true,
                greeting: *greeting,
                activity_filled: false,
            })
    }
    .dedupe();
    // Зеркало сигнала для обработчика; живёт вместе с DOM-узлом кнопки.
    let current = Mutable::new(ClickIntent::Inert);
    html!("button", {
        .future(intent_signal.for_each(clone!(current => move |next| {
            current.set_neq(next);
            async {}
        })))
        .attr("type", "button")
        .class(styles::cta_primary())
        .text("Моё поздравление")
        .event(clone!(state => move |event: events::Click| {
            intent::perform(&state, current.get(), &event);
        }))
    })
}
