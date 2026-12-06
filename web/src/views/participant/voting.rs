//! Участник в фазе voting: анонимная лента и личный бюджет лайков.

use crate::data::toggle_greeting_like;
use crate::models::GreetingItemState;
use crate::prelude::*;
use crate::state::AppState;
use crate::styles;
use futures_signals::signal::Signal;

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

fn like_enabled(
    state: &AppState,
    greeting: &GreetingItemState,
) -> impl Signal<Item = bool> + 'static {
    let own = greeting.is_mine.clone();
    let liked = greeting.liked_by_me.clone();
    let can_like = greeting.can_like.clone();
    let pending = state.pending_likes.clone();
    let greetings = state.greetings.clone();
    let number = greeting.ornament_number;
    let ended = state.session_ended_signal();

    map_ref! {
        let own = own.signal(),
        let liked = liked.signal(),
        let can_like = can_like.signal(),
        let in_flight = pending.signal_cloned().map(move |items| items.contains(&number)),
        let used = greetings.signal_vec_cloned()
            .filter_signal_cloned(|item| item.liked_by_me.signal())
            .len(),
        let total = greetings.signal_vec_cloned().len(),
        let ended = ended => {
            let limit = congratis_domain::voting_like_limit(*total);
            !*ended && !*own && *can_like && (*liked || *used < limit) && !*in_flight
        }
    }
}

fn voting_card(state: &AppState, greeting: GreetingItemState) -> Dom {
    let number = greeting.ornament_number;
    let show_like = map_ref! {
        let own = greeting.is_mine.signal(),
        let can_like = greeting.can_like.signal() => !*own && *can_like
    };
    html!("article", {
        .class(styles::feed_card())
        .attr("data-testid", "voting-card")
        .attr_signal("data-own", greeting.is_mine.signal().map(|own| if own { "true" } else { "false" }))
        .child(html!("div", {
            .class(styles::feed_text())
            .style("flex", "1")
            .child(html!("span", {
                .class(styles::feed_message())
                .text_signal(greeting.message.signal_cloned())
            }))
        }))
        .child_signal(show_like.map(clone!(state, greeting => move |show_like| {
            show_like.then(|| {
                let enabled = like_enabled(&state, &greeting);
                html!("button", {
                    .attr("type", "button")
                    .attr("data-testid", "voting-like")
                    .attr_signal("aria-label", greeting.liked_by_me.signal().map(|liked| if liked { "Убрать лайк" } else { "Поставить лайк" }))
                    .attr_signal("aria-pressed", greeting.liked_by_me.signal().map(|liked| if liked { "true" } else { "false" }))
                    .attr("title", "Нравится")
                    .prop_signal("disabled", enabled.map(|enabled| !enabled))
                    .class(styles::feed_like_button())
                    .child(html!("span", {
                        .class(styles::feed_like_icon())
                        .text_signal(greeting.liked_by_me.signal().map(|liked| if liked { "♥" } else { "♡" }))
                    }))
                    .event(clone!(state => move |_: events::Click| {
                        let state = state.clone();
                        state.app_tasks.clone().spawn(async move { toggle_greeting_like(state, number).await; });
                    }))
                })
            })
        })))
    })
}
