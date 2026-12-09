//! Тулбар: плашка роли, онлайн, «Админка», «Выйти».

use crate::prelude::*;
use crate::session::logout;
use crate::state::AppState;
use crate::styles;

pub(super) fn toolbar(state: &AppState, user: &User) -> Dom {
    let is_mine = user.role.is_participant();
    let online_count = state.realtime.online_count.clone();
    let pill_label = if is_mine {
        format!("Твой шар №{}", user.subject_id)
    } else {
        "Режим администратора".to_string()
    };
    html!("div", {
        .class(styles::toolbar())
        .child(html!("span", {.class(styles::pill()).text(&pill_label)}))
        .child_signal(state.greetings_projection.signal_cloned().map(move |projection| {
            let voting = matches!(projection, Some(congratis_api_types::greetings::GreetingsResponse::Voting { .. }));
            (!voting).then(|| html!("span", {
                .class(styles::online_count())
                .attr("aria-label", "Участников онлайн")
                .text_signal(online_count.signal().map(|count| format!("● {count} онлайн")))
            }))
        }))
        .apply_if(!is_mine, |b| b.child(html!("button", {
            .class(styles::secondary())
            .text("Админка")
            .event(|_: events::Click| routing::go_to_url("/#/admin"))
        })))
        .child(html!("button", {
            .class(styles::secondary())
            .style("position", "relative")
            .attr("type", "button")
            .attr("aria-label", "Выйти")
            .attr_signal("aria-busy", crate::browser::aria_bool(state.logout_pending.signal()))
            .prop_signal("disabled", state.logout_pending.signal())
            .child(html!("span", {
                .style_signal("opacity", state.logout_pending.signal().map(|pending| if pending { "0" } else { "1" }))
                .text("Выйти")
            }))
            .child(crate::views::components::button_spinner(state.logout_pending.signal()))
            .event(clone!(state => move |_: events::Click| logout(state.clone())))
        }))
    })
}
