//! Шапка административной панели.

use crate::prelude::*;
use crate::session::logout;
use crate::state::AppState;
use crate::styles;

pub(crate) fn admin_header(state: &AppState) -> Dom {
    html!("header", {
        .class(styles::adm_header())
        .child(html!("div", {
            .class(styles::adm_header_brand())
            .child(html!("strong", {
                .style("color", "var(--gold)")
                .style("font-size", "22px")
                .text("Congratis")
            }))
            .child(html!("span", {
                .style("color", "var(--muted)")
                .text("Панель организатора")
            }))
        }))
        .child(html!("div", {
            .class(styles::adm_header_actions())
            .child(html!("span", {
                .class(styles::adm_header_user())
                .text_signal(state.auth.signal_cloned().map(|auth| {
                    auth.user()
                        .map(|user| user.subject_id)
                        .unwrap_or_else(|| "admin".to_owned())
                }))
            }))
            .child(html!("button", {
                .class(styles::adm_header_button())
                .text("К ёлке")
                .event(|_: events::Click| routing::go_to_url("/"))
            }))
            .child(html!("button", {
                .class(styles::adm_header_button())
                .text("Выйти")
                .prop_signal("disabled", state.logout_pending.signal())
                .event(clone!(state => move |_: events::Click| logout(state.clone())))
            }))
        }))
    })
}
