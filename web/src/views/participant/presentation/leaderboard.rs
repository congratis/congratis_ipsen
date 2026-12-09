//! Финальный подиум: три самых популярных поздравления.

use crate::prelude::*;
use crate::state::AppState;
use crate::styles;
use crate::views::components::avatar_dom;
use futures_signals::signal::Signal;

pub(super) fn leaderboard(state: &AppState) -> impl Signal<Item = Option<Dom>> {
    state.leaderboard.signal_cloned().map(|entries| {
        let podium_order = [1usize, 0, 2];
        Some(html!("section", {
            .class(styles::leaderboard())
            .child(html!("h3", {.class(styles::leaderboard_title()).text("Топ-3 самых любимых поздравлений")}))
            .child(html!("div", {
                .class(styles::leaderboard_podium())
                .children(podium_order.into_iter().filter_map(|index| {
                    let entry = entries.get(index)?;
                    let rank = index + 1;
                    let height = match rank { 1 => "176px", 2 => "148px", _ => "128px" };
                    Some(html!("div", {
                        .class(styles::leaderboard_podium_item())
                        .child(avatar_dom(&entry.display_name, "", entry.avatar_url.clone()))
                        .child(html!("strong", {
                            .class(styles::leaderboard_name())
                            .style("text-align", "center")
                            .style("overflow-wrap", "anywhere")
                            .text(&entry.display_name)
                        }))
                        .child(html!("span", {
                            .class(styles::leaderboard_likes())
                            .attr("data-testid", "presentation-leaderboard-likes")
                            .text(&format!("♥ {}", entry.like_count))
                        }))
                        .child(html!("div", {
                            .class(styles::leaderboard_podium_step(rank))
                            .style("height", height)
                            .text(&rank.to_string())
                        }))
                    }))
                }))
            }))
        }))
    })
}
