//! Финальный лидерборд («пятёрка самых любимых»).

use crate::prelude::*;
use crate::state::AppState;
use crate::styles;
use crate::views::components::avatar_dom;
use futures_signals::signal::Signal;

pub(super) fn leaderboard(state: &AppState) -> impl Signal<Item = Option<Dom>> {
    state.leaderboard.signal_cloned().map(|entries| {
        Some(html!("section", {
            .class(styles::leaderboard())
            .child(html!("h3", {.class(styles::leaderboard_title()).text("Пятёрка самых любимых поздравлений")}))
            .children(entries.iter().enumerate().map(|(rank, entry)| {
                html!("div", {
                    .class(styles::leaderboard_row())
                    .child(html!("span", {.class(styles::leaderboard_rank()).text(&(rank + 1).to_string())}))
                    .child(avatar_dom(&entry.display_name, "", entry.avatar_url.clone()))
                    .child(html!("strong", {.class(styles::leaderboard_name()).text(&entry.display_name)}))
                    .child(html!("span", {.class(styles::leaderboard_likes()).text(&format!("♥ {}", entry.like_count))}))
                })
            }))
        }))
    })
}
