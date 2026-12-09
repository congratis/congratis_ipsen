//! Участник в фазе voting: анонимная лента и личный бюджет лайков.

use crate::models::GreetingItemState;
use crate::prelude::*;
use crate::state::AppState;
use crate::styles;

pub(super) fn voting_panel(state: &AppState) -> Dom {
    let state = state.clone();
    let budget = map_ref! {
        let total = state.greetings.signal_vec_cloned().len(),
        let used = state.greetings.signal_vec_cloned()
            .filter_signal_cloned(|greeting| greeting.liked_by_me.signal())
            .len() => {
                let limit = congratis_domain::voting_like_limit(*total);
                let used = (*used).min(limit);
                format!("Использовано лайков: {used} из {limit}. Осталось: {}", limit.saturating_sub(used))
            }
    };
    html!("section", {
        .class(styles::feed_section())
        .attr("aria-label", "Анонимные поздравления")
        .attr("data-testid", "voting-panel")
        .child(html!("div", {
            .class(styles::eyebrow())
            .text("ВРЕМЯ ДАРИТЬ СИМПАТИИ")
        }))
        .child(html!("h2", {
            .class(styles::dialog_title())
            .text("Анонимные пожелания")
        }))
        .child(html!("p", {
            .class(styles::lead())
            .text("Прочитайте поздравления команды и отметьте те, которые особенно понравились. Авторы останутся неизвестны до презентации.")
        }))
        .child(html!("p", {
            .class(styles::muted())
            .attr("data-testid", "voting-budget")
            .text_signal(budget)
        }))
        .child_signal(state.greetings.signal_vec_cloned().len().map(|count| {
            (count == 0).then(|| html!("p", {
                .class(styles::feed_empty())
                .text("Пока нет поздравлений для голосования.")
            }))
        }))
        .child(html!("div", {
            .class(styles::feed_items())
            .children_signal_vec(
                state.greetings.signal_vec_cloned()
                    .map(clone!(state => move |greeting| voting_card(&state, greeting)))
            )
        }))
    })
}

fn voting_card(state: &AppState, greeting: GreetingItemState) -> Dom {
    html!("article", {
        .class(styles::feed_card())
        .attr("data-testid", "voting-card")
        .attr_signal("data-own", greeting.is_mine.signal().map(|own| if own { "true" } else { "false" }))
        .child(html!("div", {
            .class(styles::feed_text())
            .style("flex", "1")
            .child(html!("span", {
                .class(styles::voting_message())
                .text_signal(greeting.message.signal_cloned())
            }))
        }))
        .child_signal(crate::like::like_slot(state, &greeting))
    })
}
