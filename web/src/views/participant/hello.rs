//! Приветствие на сцене: «Привет!» до отправки, «Привет, Имя» после (решение D2).

use super::own_ornament;
use crate::prelude::*;
use crate::state::AppState;
use crate::styles;

pub(super) fn hello(state: &AppState, user: &User) -> Option<Dom> {
    let own = own_ornament(user)?;
    let name = state.greetings.signal_vec_cloned().to_signal_cloned().map(|items| items.into_iter().map(|item| item.to_api()).collect::<Vec<_>>()).map(move |list| {
        list.iter()
            .find(|g| g.ornament_number == own)
            .map(|g| g.first_name.trim().to_string())
            .filter(|name| !name.is_empty())
    });
    Some(html!("h2", {
        .class(styles::hello())
        .child_signal(name.map(|name| {
            Some(match name {
                Some(name) => html!("span", {
                    .text("Привет, ")
                    .child(html!("span", {.class(styles::hello_name()).text(&name)}))
                }),
                None => html!("span", {.text("Привет!")}),
            })
        }))
    }))
}
