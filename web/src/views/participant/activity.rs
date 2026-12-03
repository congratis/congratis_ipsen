//! Реактивная лента событий: только автор и факт отправки, без текста поздравления.

use crate::prelude::*;
use crate::state::AppState;
use crate::styles;
use crate::views::components::avatar_dom;

pub(super) fn activity_feed(state: &AppState) -> Dom {
    html!("section", {
        .class(styles::feed_section())
        .attr("aria-label", "События команды")
        .attr("data-testid", "activity-feed")
        .child(html!("div", {
            .class(styles::feed_tabs())
            .child(html!("h2", {
                .class(styles::dialog_title())
                .text("Лента событий")
            }))
            .child(html!("span", {
                .class(styles::feed_count())
                .attr("data-testid", "submitted-count")
                .text_signal(map_ref! {
                    let submitted = state.submitted_count.signal(),
                    let total = state.campaign_count.signal() => format!("{} / {}", (*submitted).min(*total), *total)
                })
            }))
        }))
        .child_signal(state.activity.signal_cloned().map(|items| {
            Some(if items.is_empty() {
                html!("p", {
                    .class(styles::feed_empty())
                    .text("Пока никто не отправил поздравление.")
                })
            } else {
                html!("div", {
                    .class(styles::feed_items())
                    .children(items.into_iter().map(|item| {
                        html!("article", {
                            .class(styles::feed_card())
                            .attr("data-testid", "activity-item")
                            .attr("data-participant-number", &item.participant_number.to_string())
                            .child(avatar_dom(
                                &item.author.surname,
                                &item.author.first_name,
                                item.author.avatar_url.clone(),
                            ))
                            .child(html!("span", {
                                .class(styles::feed_text())
                                .child(html!("b", {
                                    .class(styles::feed_name())
                                    .text(&item.author.display_name)
                                }))
                                .child(html!("span", {
                                    .class(styles::feed_message())
                                    .text("отправил(-а) поздравление")
                                }))
                            }))
                        })
                    }).collect::<Vec<_>>())
                })
            })
        }))
    })
}
