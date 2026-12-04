//! Участник в фазе voting: анонимная лента и личный бюджет лайков.

use crate::data::toggle_greeting_like;
use crate::prelude::*;
use crate::state::AppState;
use crate::styles;

pub(super) fn voting_panel(state: &AppState) -> Dom {
    let state = state.clone();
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
        .child_signal(map_ref! {
            let greetings = state.greetings.signal_vec_cloned().to_signal_cloned().map(|items| items.into_iter().map(|item| item.to_api()).collect::<Vec<_>>()),
            let pending = state.pending_likes.signal_cloned() => (greetings.clone(), pending.clone())
        }.map(clone!(state => move |(items, pending)| {
            let limit = congratis_domain::voting_like_limit(items.len());
            let used = items.iter().filter(|item| item.liked_by_me).count();
            let remaining = limit.saturating_sub(used);
            let progress = format!("Использовано лайков: {used} из {limit}. Осталось: {remaining}");
            Some(html!("div", {
                .child(html!("p", {
                    .class(styles::muted())
                    .attr("data-testid", "voting-budget")
                    .text(&progress)
                }))
                .apply_if(items.is_empty(), |builder| {
                    builder.child(html!("p", {
                        .class(styles::feed_empty())
                        .text("Пока нет поздравлений для голосования.")
                    }))
                })
                .apply_if(!items.is_empty(), |builder| {
                    builder.child(html!("div", {
                        .class(styles::feed_items())
                        .children(items.into_iter().map(|greeting| {
                            let is_own = greeting.is_mine;
                            let liked = greeting.liked_by_me;
                            let in_flight = pending.contains(&greeting.ornament_number);
                            let can_add = greeting.can_like && used < limit;
                            let enabled = !is_own && (liked || can_add) && !in_flight;
                            let number = greeting.ornament_number;
                            html!("article", {
                                .class(styles::feed_card())
                                .attr("data-testid", "voting-card")
                                .attr("data-own", if is_own { "true" } else { "false" })
                                .child(html!("div", {
                                    .class(styles::feed_text())
                                    .style("flex", "1")
                                    .child(html!("span", {
                                        .class(styles::feed_message())
                                        .text(&greeting.message)
                                    }))
                                }))
                                .apply_if(!is_own, |builder| {
                                    builder.child(html!("button", {
                                        .attr("type", "button")
                                        .attr("data-testid", "voting-like")
                                        .attr("aria-label", if liked { "Убрать лайк" } else { "Поставить лайк" })
                                        .attr("aria-pressed", if liked { "true" } else { "false" })
                                        .attr("title", if liked { "Убрать лайк" } else if used >= limit { "Лимит лайков исчерпан" } else { "Нравится" })
                                        .apply_if(!enabled, |button| button.attr("disabled", ""))
                                        .class(styles::feed_like_button())
                                        .child(html!("span", {
                                            .class(styles::feed_like_icon())
                                            .text(if liked { "♥" } else { "♡" })
                                        }))
                                        .event(clone!(state => move |_: events::Click| {
                                            if enabled {
                                                let state = state.clone();
                                                spawn_local(async move {
                                                    toggle_greeting_like(state, number).await;
                                                });
                                            }
                                        }))
                                    }))
                                })
                            })
                        }).collect::<Vec<_>>())
                    }))
                })
            }))
        })))
    })
}
