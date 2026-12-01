//! Вкладки ленты поздравлений и рейтинга по лайкам.

use super::own_ornament;
use crate::data::toggle_greeting_like;
use crate::dialog::{open_dialog, remember_dialog_trigger};
use crate::prelude::*;
use crate::state::AppState;
use crate::styles;
use crate::views::components::{avatar_dom, choice_group, ChoiceLook, ChoiceSemantics};

const FEED_TABS: [(bool, &str); 2] = [(false, "Лента"), (true, "Топ ♥")];

/// Вкладки «Лента» и «Топ ♥». Список рейтинга сортируется на клиенте.
pub(super) fn greeting_feed(state: &AppState, user: &User) -> Dom {
    let state = state.clone();
    let own = own_ornament(user);
    let top_tab = Mutable::new(false);
    html!("section", {
        .class(styles::feed_section())
        .attr("aria-label", "Поздравления команды")
        .child(html!("div", {
            .class(styles::feed_tabs())
            .child(choice_group(
                "Разделы поздравлений",
                &FEED_TABS,
                &top_tab,
                ChoiceLook::Pill,
                ChoiceSemantics::Toggle,
            ))
            .child(html!("span", {
                .class(styles::feed_count())
                .text_signal(state.greetings.signal_ref(|items| items.len()).map(|count| format!("{count} поздравлений")))
            }))
        }))
        .child_signal(map_ref! {
            let greetings = state.greetings.signal_cloned(),
            let top = top_tab.signal() => (greetings.clone(), *top)
        }.map(clone!(state => move |(greetings, top)| {
            let mut items = greetings;
            if top {
                items.sort_by(|a, b| b.like_count.cmp(&a.like_count).then_with(|| a.ornament_number.cmp(&b.ornament_number)));
            }
            Some(if items.is_empty() {
                html!("p", {
                    .class(styles::feed_empty())
                    .text(if top { "Пока нет поздравлений для рейтинга." } else { "Пока нет опубликованных поздравлений. Первое пожелание может появиться здесь." })
                })
            } else {
                html!("div", {
                    .class(styles::feed_items())
                    .children(items.into_iter()
                        .map(|greeting| greeting_card(&state, greeting, own, top))
                        .collect::<Vec<_>>())
                })
            })
        })))
    })
}

fn greeting_card(state: &AppState, greeting: Greeting, own: Option<i16>, top: bool) -> Dom {
    let is_own = own == Some(greeting.ornament_number);
    let can_like = own.is_some() && !is_own;
    let label = format!("Открыть поздравление от {}", greeting.display_name);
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
                    .text(&greeting.display_name)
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
            .attr("aria-label", &format!("{}Нравится: {} лайков", if greeting.liked_by_me { "Убрать отметку. " } else { "Нравится. " }, greeting.like_count))
            .attr("title", if is_own { "Своё поздравление нельзя лайкнуть" } else if !can_like { "Лайки доступны участникам" } else { "Нравится" })
            .apply_if(!can_like, |builder| builder.attr("disabled", ""))
            .prop_signal("disabled", state.pending_likes.signal_ref({
                let number = greeting.ornament_number;
                move |pending| !can_like || pending.contains(&number)
            }))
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
            .child(html!("small", {
                .class(styles::feed_like_count())
                .text_signal(state.greetings.signal_ref({
                    let number = greeting.ornament_number;
                    move |items| items.iter().find(|item| item.ornament_number == number).map(|item| item.like_count.to_string()).unwrap_or_else(|| "0".to_owned())
                }))
            }))
            .event(clone!(state => move |_: events::Click| {
                if can_like {
                    let state = state.clone();
                    spawn_local(async move { toggle_greeting_like(state, greeting.ornament_number).await; });
                }
            }))
        }))
        .apply_if(top, |b| b.attr("data-ranking", "true"))
    })
}
