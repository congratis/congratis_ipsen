//! Вкладки ленты поздравлений и рейтинга по лайкам.

use crate::data::toggle_greeting_like;
use crate::dialog::{open_dialog, remember_dialog_trigger};
use crate::prelude::*;
use crate::state::AppState;
use crate::views::components::avatar_dom;
use super::own_ornament;

/// Вкладки «Лента» и «Топ ♥». Список рейтинга сортируется на клиенте.
pub(super) fn greeting_feed(state: &AppState, user: &User) -> Dom {
    let state = state.clone();
    let own = own_ornament(user);
    let top_tab = Mutable::new(false);
    html!("section", {
        .style("width", "100%")
        .style("margin", "20px 0 8px")
        .attr("aria-label", "Поздравления команды")
        .child(html!("div", {
            .style("display", "flex")
            .style("align-items", "center")
            .style("gap", "8px")
            .style("margin-bottom", "14px")
            .child(tab_button("Лента", false, &top_tab))
            .child(tab_button("Топ ♥", true, &top_tab))
            .child(html!("span", {
                .style("margin-left", "auto")
                .style("font-size", "12px")
                .style("color", "var(--muted)")
                .text_signal(state.greetings.signal_ref(|items| items.len()).map(|count| format!("{count} поздравлений")))
            }))
        }))
        .child_signal(map_ref! {
            let greetings = state.greetings.signal_cloned(),
            let top = top_tab.signal() => (greetings, *top)
        }.map(clone!(state => move |(greetings, top)| {
            let mut items = greetings.clone();
            if top {
                items.sort_by(|a, b| b.like_count.cmp(&a.like_count).then_with(|| a.ornament_number.cmp(&b.ornament_number)));
            }
            Some(if items.is_empty() {
                html!("p", {
                    .style("margin", "0")
                    .style("padding", "18px")
                    .style("border", "1px solid var(--line)")
                    .style("border-radius", "14px")
                    .style("color", "var(--muted)")
                    .style("text-align", "center")
                    .text(if top { "Пока нет поздравлений для рейтинга." } else { "Пока нет опубликованных поздравлений. Первое пожелание может появиться здесь." })
                })
            } else {
                html!("div", {
                    .style("display", "flex")
                    .style("flex-direction", "column")
                    .style("gap", "9px")
                    .children(items.into_iter()
                        .map(|greeting| greeting_card(&state, greeting, own, top))
                        .collect::<Vec<_>>())
                })
            })
        })))
    })
}

fn tab_button(label: &'static str, selected: bool, top_tab: &Mutable<bool>) -> Dom {
    html!("button", {
        .attr("type", "button")
        .attr("role", "tab")
        .attr_signal("aria-selected", top_tab.signal().map(move |top| if top == selected { "true" } else { "false" }))
        .style("border", "1px solid var(--line)")
        .style("border-radius", "999px")
        .style("padding", "9px 15px")
        .style("font", "600 13px 'DM Sans',sans-serif")
        .style_signal("background", top_tab.signal().map(move |top| if top == selected { "var(--gold)" } else { "transparent" }))
        .style_signal("color", top_tab.signal().map(move |top| if top == selected { "#17231c" } else { "var(--cream)" }))
        .text(label)
        .event(clone!(top_tab => move |_: events::Click| top_tab.set(selected)))
    })
}

fn greeting_card(state: &AppState, greeting: Greeting, own: Option<i16>, top: bool) -> Dom {
    let is_own = own == Some(greeting.ornament_number);
    let can_like = own.is_some() && !is_own;
    let label = format!("Открыть поздравление от {}", greeting.display_name);
    html!("article", {
        .style("display", "flex")
        .style("align-items", "center")
        .style("gap", "10px")
        .style("padding", "10px")
        .style("border", "1px solid var(--line)")
        .style("border-radius", "14px")
        .style("background", "#071e19a8")
        .child(html!("button", {
            .attr("type", "button")
            .attr("aria-label", &label)
            .style("display", "flex")
            .style("align-items", "flex-start")
            .style("gap", "10px")
            .style("flex", "1")
            .style("min-width", "0")
            .style("padding", "0")
            .style("text-align", "left")
            .style("border", "0")
            .style("background", "transparent")
            .style("color", "var(--cream)")
            .child(avatar_dom(&greeting.surname, &greeting.first_name, greeting.avatar_url.clone()))
            .child(html!("span", {
                .style("display", "flex")
                .style("flex-direction", "column")
                .style("gap", "5px")
                .style("min-width", "0")
                .child(html!("b", {
                    .style("font-size", "13px")
                    .style("color", "var(--gold)")
                    .text(&greeting.display_name)
                }))
                .child(html!("span", {
                    .style("font-size", "13px")
                    .style("line-height", "1.45")
                    .style("color", "#d9e3da")
                    .style("display", "-webkit-box")
                    .style("-webkit-box-orient", "vertical")
                    .style("-webkit-line-clamp", "3")
                    .style("overflow", "hidden")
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
            .style("display", "flex")
            .style("flex-direction", "column")
            .style("align-items", "center")
            .style("justify-content", "center")
            .style("gap", "2px")
            .style("min-width", "48px")
            .style("padding", "6px 4px")
            .style("border", "0")
            .style("border-radius", "10px")
            .style("background", "transparent")
            .style_signal("color", state.greetings.signal_ref({
                let number = greeting.ornament_number;
                move |items| if items.iter().find(|item| item.ornament_number == number).is_some_and(|item| item.liked_by_me) { "var(--gold)" } else { "var(--muted)" }
            }))
            .child(html!("span", {
                .style("font-size", "20px")
                .text_signal(state.greetings.signal_ref({
                    let number = greeting.ornament_number;
                    move |items| if items.iter().find(|item| item.ornament_number == number).is_some_and(|item| item.liked_by_me) { "♥" } else { "♡" }
                }))
            }))
            .child(html!("small", {
                .style("font-size", "11px")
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
