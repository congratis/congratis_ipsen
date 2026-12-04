//! Приветствие на сцене: «Привет!» до отправки, «Привет, Имя» после (решение D2).

use super::own_ornament;
use crate::prelude::*;
use crate::state::AppState;
use crate::styles;

pub(super) fn hello(state: &AppState, user: &User) -> Option<Dom> {
    let own = own_ornament(user)?;
    let name = state
        .greetings
        .signal_vec_cloned()
        .to_signal_cloned()
        .map(move |items| {
            items
                .into_iter()
                .find(|item| item.ornament_number == own)
                .map(|item| item.first_name.signal_cloned())
        });
    Some(html!("h2", {
        .class(styles::hello())
        .child_signal(name.map(|name| {
            Some(match name {
                Some(name) => html!("span", {
                    .text("Привет, ")
                    .child(html!("span", {
                        .class(styles::hello_name())
                        .text_signal(name.map(|name| name.trim().to_owned()))
                    }))
                }),
                None => html!("span", {.text("Привет!")}),
            })
        }))
    }))
}
