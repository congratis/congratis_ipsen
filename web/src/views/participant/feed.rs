//! Лента поздравлений участников.

use crate::data::toggle_greeting_like;
use crate::dialog::remember_dialog_trigger;
use crate::models::GreetingItemState;
use crate::prelude::*;
use crate::state::{ActiveDialog, AppState};
use crate::styles;
use crate::views::components::avatar_dom;

/// Лента опубликованных поздравлений.
pub(super) fn greeting_feed(state: &AppState, user: &User) -> Dom {
    let state = state.clone();
    let _ = user;
    html!("section", {
        .class(styles::feed_section())
        .attr("aria-label", "Поздравления команды")
        .child(html!("div", {
            .class(styles::feed_tabs())
            .child(html!("span", {
                .class(styles::choice_pill())
                .class(styles::choice_pill_active())
                .text("Лента")
            }))
            .child(html!("span", {
                .class(styles::feed_count())
                .text_signal(state.greetings.signal_vec_cloned().len().map(|count| format!("{count} поздравлений")))
            }))
        }))
        .child_signal(state.greetings.signal_vec_cloned().len().map(|count| {
            (count == 0).then(|| html!("p", {
                .class(styles::feed_empty())
                .text("Пока нет опубликованных поздравлений. Первое пожелание может появиться здесь.")
            }))
        }))
        .child(html!("div", {
            .class(styles::feed_items())
            .children_signal_vec(
                state.greetings.signal_vec_cloned()
                    .map(clone!(state => move |greeting| greeting_card(&state, greeting)))
            )
        }))
    })
}

fn greeting_card(state: &AppState, greeting: GreetingItemState) -> Dom {
    let ornament_number = greeting.ornament_number;
    html!("article", {
        .class(styles::feed_card())
        .child(html!("button", {
            .attr("type", "button")
            .attr_signal("aria-label", greeting.display_name.signal_cloned().map(|name| {
                if name.is_empty() { "Открыть поздравление".to_owned() }
                else { format!("Открыть поздравление от {name}") }
            }))
            .class(styles::feed_open_button())
            .child_signal(map_ref! {
                let surname = greeting.surname.signal_cloned(),
                let first_name = greeting.first_name.signal_cloned(),
                let avatar = greeting.avatar_url.signal_cloned() =>
                    Some(avatar_dom(surname, first_name, avatar.clone()))
            })
            .child(html!("span", {
                .class(styles::feed_text())
                .child(html!("b", {
                    .class(styles::feed_name())
                    .text_signal(greeting.display_name.signal_cloned().map(|name| {
                        if name.is_empty() { "Анонимное поздравление".to_owned() } else { name }
                    }))
                }))
                .child(html!("span", {
                    .class(styles::feed_message())
                    .text_signal(greeting.message.signal_cloned())
                }))
            }))
            .event(clone!(state => move |event: events::Click| {
                remember_dialog_trigger(&state, &event);
                state.active_dialog.set(Some(ActiveDialog::Greeting(ornament_number)));
            }))
        }))
        .child(html!("button", {
            .attr("type", "button")
            .attr_signal("aria-label", greeting.liked_by_me.signal().map(|liked| {
                if liked { "Убрать отметку. Нравится".to_owned() } else { "Нравится".to_owned() }
            }))
            .attr("title", "Нравится")
            .prop_signal("disabled", map_ref! {
                let can_like = greeting.can_like.signal(),
                let ended = state.session_ended_signal() => !*can_like || *ended
            })
            .class(styles::feed_like_button())
            .style_signal("color", greeting.liked_by_me.signal().map(|liked| {
                if liked { "var(--gold)" } else { "var(--muted)" }
            }))
            .child(html!("span", {
                .class(styles::feed_like_icon())
                .text_signal(greeting.liked_by_me.signal().map(|liked| if liked { "♥" } else { "♡" }))
            }))
            .event(clone!(state => move |_: events::Click| {
                let state = state.clone();
                state.app_tasks.clone().spawn(async move { toggle_greeting_like(state, ornament_number).await; });
            }))
        }))
    })
}
