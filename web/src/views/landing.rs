//! Лендинг и экран загрузки.

use crate::prelude::*;
use crate::state::AppState;
use crate::styles;

pub(crate) fn loading_screen() -> Dom {
    html!("main", {
        .class(styles::shell(false))
        .attr("aria-busy", "true")
        .child(html!("h1", {.text("Загрузка…")}))
    })
}

pub(crate) fn landing_screen(state: AppState) -> Dom {
    html!("main", {
        .class(styles::shell(false))
        .child(html!("div", {.class(styles::eyebrow()).text("A LITTLE CHRISTMAS MAGIC")}))
        .child(html!("h1", {
            .text("Ёлка добрых ")
            .child(html!("span", {.text("пожеланий")}))
        }))
        .child(html!("div", {
            .class(styles::no_invitation_art())
            .child(html!("img", {
                .class(styles::no_invitation_img())
                .attr("src", "/no-invitation.webp")
                .attr("alt", "У Вас нет приглашения? Свяжитесь с администратором.")
                .attr("loading", "eager")
                .attr("decoding", "async")
            }))
        }))
        .child(html!("div", {
            .class(styles::note())
            .text_signal(state.note.signal_cloned())
        }))
        .child(html!("button", {
            .class(styles::primary())
            .text("Вход администратора")
            .event(|_: events::Click| routing::go_to_url("/#/admin"))
        }))
    })
}
