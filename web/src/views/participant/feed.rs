//! Лента опубликованных поздравлений участника.

use crate::dialog::{open_dialog, remember_dialog_trigger};
use crate::prelude::*;
use crate::state::AppState;
use crate::views::components::avatar_dom;

/// Реактивная лента: обновляется из общего состояния, в том числе после SSE.
pub(super) fn greeting_feed(state: &AppState) -> Dom {
    let state = state.clone();
    html!("section", {
        .style("width", "100%")
        .style("margin", "20px 0 8px")
        .attr("aria-label", "Лента поздравлений")
        .child(html!("div", {
            .style("display", "flex")
            .style("align-items", "baseline")
            .style("justify-content", "space-between")
            .style("gap", "12px")
            .style("margin-bottom", "12px")
            .child(html!("h2", {
                .style("margin", "0")
                .style("font", "600 22px 'Playfair Display',serif")
                .style("color", "var(--gold)")
                .text("Лента")
            }))
            .child(html!("span", {
                .style("font-size", "12px")
                .style("color", "var(--muted)")
                .text_signal(state.greetings.signal_ref(|items| items.len()).map(|count| format!("{count} поздравлений")))
            }))
        }))
        .child_signal(state.greetings.signal_cloned().map(clone!(state => move |greetings| {
            if greetings.is_empty() {
                html!("p", {
                    .style("margin", "0")
                    .style("padding", "18px")
                    .style("border", "1px solid var(--line)")
                    .style("border-radius", "14px")
                    .style("color", "var(--muted)")
                    .style("text-align", "center")
                    .text("Пока нет опубликованных поздравлений. Первое пожелание может появиться здесь.")
                })
            } else {
                html!("div", {
                    .style("display", "flex")
                    .style("flex-direction", "column")
                    .style("gap", "9px")
                    .children(greetings.into_iter().map(clone!(state => move |greeting| {
                        let label = format!("Открыть поздравление от {}", greeting.display_name);
                        html!("button", {
                            .attr("type", "button")
                            .attr("aria-label", &label)
                            .style("display", "flex")
                            .style("align-items", "flex-start")
                            .style("gap", "12px")
                            .style("width", "100%")
                            .style("padding", "12px")
                            .style("text-align", "left")
                            .style("border", "1px solid var(--line)")
                            .style("border-radius", "14px")
                            .style("background", "#071e19a8")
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
                            .event(clone!(state => move |event: events::Click| {
                                remember_dialog_trigger(&state, &event);
                                state.selected.set(Some(greeting.clone()));
                                open_dialog("greeting-dialog");
                            }))
                        }
                    })))
                })
            }
        })))
    })
}
