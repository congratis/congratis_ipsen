//! Шапка экрана: надпись, заголовок, подзаголовок кампании, лид.

use crate::prelude::*;
use crate::state::AppState;
use crate::styles;

pub(super) fn hero(state: &AppState) -> Vec<Dom> {
    vec![
        html!("div", {.class(styles::eyebrow()).text("A LITTLE CHRISTMAS MAGIC")}),
        html!("h1", {.class(styles::hero_title()).text("Ёлка добрых ").child(html!("span", {.text("пожеланий")}))}),
        html!("p", {.class(styles::team_subtitle()).text_signal(state.campaign_title.signal_cloned())}),
        html!("p", {.class(styles::lead()).text("Выбери шар — внутри тебя ждёт новогоднее поздравление. Все пожелания команды собраны на одной ёлке.")}),
    ]
}
