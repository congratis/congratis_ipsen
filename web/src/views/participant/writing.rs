//! Участник в фазе writing: собственный шар, форма и личное поздравление.

use super::own_ornament;
use crate::dialog::remember_dialog_trigger;
use crate::prelude::*;
use crate::state::{ActiveDialog, AppState};
use crate::styles;
use crate::views::components::avatar_row_dom;
use crate::views::submission_form::show_form;

pub(super) fn writing_panel(state: &AppState, user: &User) -> Dom {
    let own = own_ornament(user);
    let greeting = state
        .greetings
        .signal_vec_cloned()
        .to_signal_cloned()
        .map(move |items| {
            items
                .into_iter()
                .find(|item| Some(item.ornament_number) == own)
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
                    .child_signal(map_ref! {
                        let surname = greeting.surname.signal_cloned(),
                        let first_name = greeting.first_name.signal_cloned(),
                        let avatar = greeting.avatar_url.signal_cloned() =>
                            Some(avatar_row_dom(surname, first_name, avatar.clone()))
                    })
                    .child(html!("span", {
                        .class(styles::writing_greeting_label())
                        .attr("data-testid", "writing-greeting-label")
                        .text("Моё пожелание")
                    }))
                    .child(html!("button", {
                        .class(styles::writing_view_button())
                        .attr("type", "button")
                        .attr("aria-label", "Посмотреть своё поздравление")
                        .attr("title", "Посмотреть своё поздравление")
                        .attr("data-testid", "writing-view-greeting")
                        .child(crate::icons::icon(crate::icons::Icon::Eye))
                        .event(clone!(state, greeting => move |event: events::Click| {
                            remember_dialog_trigger(&state, &event);
                            state.active_dialog.set(Some(ActiveDialog::Greeting(greeting.ornament_number)));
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
