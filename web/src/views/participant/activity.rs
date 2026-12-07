//! Реактивная лента событий: только автор и факт отправки, без текста поздравления.

use crate::prelude::*;
use crate::state::AppState;
use crate::styles;
use crate::views::components::avatar_row_dom;
use congratis_api_types::greetings::GreetingActivity;

fn activity_card(item: &GreetingActivity) -> Dom {
    html!("article", {
        .class(styles::feed_card())
        .attr("data-testid", "activity-item")
        .attr("data-ornament-number", &item.participant_number.to_string())
        .child(avatar_row_dom(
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
}

pub(super) fn activity_feed(state: &AppState) -> Dom {
    let activity = state.activity.clone();
    // Переключение «пусто / есть события» пересобирает только контейнер; сами карточки
    // добавляются и удаляются по diff'ам `MutableVec`, а не пересоздаются на каждой сверке.
    let is_empty = state
        .activity
        .signal_vec_cloned()
        .len()
        .map(|len| len == 0)
        .dedupe();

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
        .child_signal(is_empty.map(move |is_empty| {
            Some(if is_empty {
                html!("p", {
                    .class(styles::feed_empty())
                    .text("Пока никто не отправил поздравление.")
                })
            } else {
                html!("div", {
                    .class(styles::feed_items())
                    .children_signal_vec(
                        activity
                            .signal_vec_cloned()
                            .map(|item| activity_card(&item))
                    )
                })
            })
        }))
    })
}
