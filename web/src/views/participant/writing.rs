//! Участник в фазе writing: собственный шар, форма и личное поздравление.

use super::own_ornament;
use crate::dialog::{open_dialog, remember_dialog_trigger};
use crate::prelude::*;
use crate::state::AppState;
use crate::styles;
use crate::views::components::avatar_dom;
use crate::views::submission_form::show_form;

pub(super) fn writing_panel(state: &AppState, user: &User) -> Dom {
    let own = own_ornament(user);
    let greeting = state.greetings.signal_ref(move |items| {
        items
            .iter()
            .find(|item| Some(item.ornament_number) == own)
            .cloned()
    });
    let progress = map_ref! {
        let submitted = state.submitted_count.signal(),
        let total = state.campaign_count.signal() => {
            format!("{} из {} участников уже поделились пожеланиями", (*submitted).min(*total), *total)
        }
    };

    html!("section", {
        .class(styles::feed_section())
        .attr("aria-label", "Ваше поздравление")
        .attr("data-testid", "writing-panel")
        .child(html!("div", {
            .class(styles::eyebrow())
            .text("ВАША НОВОГОДНЯЯ ИСТОРИЯ")
        }))
        .child(html!("h2", {
            .class(styles::dialog_title())
            .text("Ваш шар на общей ёлке")
        }))
        .child(html!("p", {
            .class(styles::lead())
            .text("Добавьте своё пожелание — оно появится на ёлке и станет частью общего новогоднего поздравления.")
        }))
        .child_signal(greeting.map(clone!(state => move |greeting| {
            Some(match greeting {
                Some(greeting) => html!("article", {
                    .class(styles::feed_card())
                    .attr("data-testid", "writing-greeting")
                    .child(avatar_dom(
                        &greeting.surname,
                        &greeting.first_name,
                        greeting.avatar_url.clone(),
                    ))
                    .child(html!("div", {
                        .class(styles::feed_text())
                        .child(html!("b", {
                            .class(styles::feed_name())
                            .text("Ваше поздравление")
                        }))
                        .child(html!("span", {
                            .class(styles::feed_message())
                            .text(&greeting.message)
                        }))
                    }))
                    .child(html!("button", {
                        .class(styles::cta_secondary())
                        .attr("type", "button")
                        .text("Посмотреть своё поздравление")
                        .event(clone!(state, greeting => move |event: events::Click| {
                            remember_dialog_trigger(&state, &event);
                            state.selected.set(Some(greeting.clone()));
                            open_dialog("greeting-dialog");
                        }))
                    }))
                }),
                None => html!("div", {
                    .class(styles::feed_empty())
                    .attr("data-testid", "writing-empty")
                    .child(html!("p", {
                        .text("Ваш шар пока ждёт пожелания. Самое время добавить несколько тёплых слов!")
                    }))
                    .child(html!("button", {
                        .class(styles::cta_primary())
                        .attr("type", "button")
                        .attr("data-testid", "writing-create")
                        .text("Написать поздравление")
                        .event(clone!(state => move |event: events::Click| {
                            remember_dialog_trigger(&state, &event);
                            show_form(state.clone());
                        }))
                    }))
                })
            })
        })))
        .child(html!("p", {
            .class(styles::muted())
            .attr("data-testid", "writing-progress")
            .text_signal(progress)
        }))
    })
}
