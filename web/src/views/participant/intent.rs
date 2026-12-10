//! Единственный исполнитель `ClickIntent`: решение принимает `click_intent`, здесь — эффект.

use crate::dialog::remember_dialog_trigger;
use crate::prelude::*;
use crate::state::{ActiveDialog, AppState};
use crate::util::set_note;
use crate::views::submission_form::show_form;
use crate::views::tree_rules::ClickIntent;

pub(super) fn perform(state: &AppState, intent: ClickIntent, event: &events::Click) {
    match intent {
        ClickIntent::OpenGreeting(slot) => {
            remember_dialog_trigger(state, event);
            state.active_dialog.set(Some(ActiveDialog::Greeting(slot)));
        }
        ClickIntent::OpenForm => {
            remember_dialog_trigger(state, event);
            show_form(state);
        }
        ClickIntent::Note(text) => set_note(state, text),
        ClickIntent::Inert => {}
    }
}
