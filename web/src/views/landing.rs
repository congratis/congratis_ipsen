//! Лендинг и экран загрузки.

use crate::prelude::*;
use crate::state::AppState;

pub(crate) fn loading_screen() -> Dom {
    html!("main", {
        .class("shell")
        .attr("aria-busy", "true")
        .child(html!("h1", {.text("Загрузка…")}))
    })
}

pub(crate) fn landing_screen(state: AppState) -> Dom {
    html!("main", {
        .class("shell")
        .child(html!("div", {.class("eyebrow").text("A LITTLE CHRISTMAS MAGIC")}))
        .child(html!("h1", {
            .text("Ёлка добрых ")
            .child(html!("span", {.text("пожеланий")}))
        }))
        .child(html!("div", {
            .class("no-invitation-art")
            .child(html!("img", {
                .attr("src", "/no-invitation.webp")
                .attr("alt", "У Вас нет приглашения? Свяжитесь с администратором.")
                .attr("loading", "eager")
                .attr("decoding", "async")
            }))
        }))
        .child(html!("div", {.class("note").text_signal(state.note.signal_cloned())}))
        .child(html!("button", {
            .class("primary")
            .text("Вход администратора")
            .event(|_: events::Click| routing::go_to_url("/#/admin"))
        }))
    })
}
