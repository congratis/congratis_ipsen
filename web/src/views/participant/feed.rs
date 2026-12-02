//! Лента поздравлений участников.

use crate::data::toggle_greeting_like;
use crate::dialog::{open_dialog, remember_dialog_trigger};
use crate::prelude::*;
use crate::state::AppState;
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
                .text_signal(state.greetings.signal_ref(|items| items.len()).map(|count| format!("{count} поздравлений")))
            }))
        }))
        .child_signal(map_ref! {
            let greetings = state.greetings.signal_cloned(),
            => greetings.clone()
        }.map(clone!(state => move |items| {
            Some(if items.is_empty() {
                html!("p", {
                    .class(styles::feed_empty())
                    .text("Пока нет опубликованных поздравлений. Первое пожелание может появиться здесь.")
                })
            } else {
                html!("div", {
                    .class(styles::feed_items())
                    .children(items.into_iter()
                        .map(|greeting| greeting_card(&state, greeting))
                        .collect::<Vec<_>>())
                })
            })
        })))
    })
}

fn greeting_card(state: &AppState, greeting: Greeting) -> Dom {
    let is_own = greeting.is_mine;
    let can_like = greeting.can_like;
    let title = if greeting.display_name.is_empty() {
        "Анонимное поздравление"
    } else {
        greeting.display_name.as_str()
    };
    let label = if greeting.display_name.is_empty() {
        "Открыть поздравление".to_owned()
    } else {
        format!("Открыть поздравление от {}", greeting.display_name)
    };
    html!("article", {
        .class(styles::feed_card())
        .child(html!("button", {
            .attr("type", "button")
            .attr("aria-label", &label)
            .class(styles::feed_open_button())
            .child(avatar_dom(&greeting.surname, &greeting.first_name, greeting.avatar_url.clone()))
            .child(html!("span", {
                .class(styles::feed_text())
                .child(html!("b", {
                    .class(styles::feed_name())
                    .text(title)
                }))
                .child(html!("span", {
                    .class(styles::feed_message())
                    .text(&greeting.message)
                }))
            }))
             .event(clone!(state, greeting => move |event: events::Click| {
                remember_dialog_trigger(&state, &event);
                state.selected.set(Some(greeting.clone()));
                open_dialog("greeting-dialog");
            }))
        }))
        .child(html!("button", {
            .attr("type", "button")
            .attr("aria-label", &format!("{}Нравится", if greeting.liked_by_me { "Убрать отметку. " } else { "" }))
            .attr("title", if is_own { "Своё поздравление нельзя лайкнуть" } else if !can_like { "Лайки доступны участникам" } else { "Нравится" })
            .apply_if(!can_like, |builder| builder.attr("hidden", "").attr("disabled", ""))
            .class(styles::feed_like_button())
            .style_signal("color", state.greetings.signal_ref({
                let number = greeting.ornament_number;
                move |items| if items.iter().find(|item| item.ornament_number == number).is_some_and(|item| item.liked_by_me) { "var(--gold)" } else { "var(--muted)" }
            }))
            .child(html!("span", {
                .class(styles::feed_like_icon())
                .text_signal(state.greetings.signal_ref({
                    let number = greeting.ornament_number;
                    move |items| if items.iter().find(|item| item.ornament_number == number).is_some_and(|item| item.liked_by_me) { "♥" } else { "♡" }
                }))
            }))
            .event(clone!(state => move |_: events::Click| {
                if can_like {
                    let state = state.clone();
                    spawn_local(async move { toggle_greeting_like(state, greeting.ornament_number).await; });
                }
            }))
        }))
    })
}
