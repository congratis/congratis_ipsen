//! Единые пустые состояния и уведомления админки.

use crate::prelude::*;
use crate::styles;

pub(crate) fn empty_state(title: &'static str, description: &'static str) -> Dom {
    html!("section", {
        .class(styles::adm_empty_state())
        .child(html!("strong", {.text(title)}))
        .child(html!("p", {.text(description)}))
    })
}

/// Ошибка первичной загрузки с возможностью скрыть подробности и повторить запрос.
pub(crate) fn load_error(
    title: &'static str,
    error: String,
    hidden: bool,
    retry: impl Fn() + 'static,
    hide: impl Fn() + 'static,
) -> Dom {
    let description = if hidden {
        "Подробности ошибки скрыты. Повторите загрузку, чтобы получить данные.".to_owned()
    } else {
        error
    };
    html!("section", {
        .class(styles::adm_empty_state())
        .attr("role", if hidden { "status" } else { "alert" })
        .child(html!("strong", {.text(title)}))
        .child(html!("p", {.text(&description)}))
        .child(html!("div", {
            .style("display", "flex")
            .style("flex-wrap", "wrap")
            .style("gap", "8px")
            .child(html!("button", {
                .class(styles::adm_header_button())
                .attr("type", "button")
                .text("Повторить")
                .event(move |_: events::Click| retry())
            }))
            .apply_if(!hidden, move |b| b.child(html!("button", {
                .class(styles::adm_item_button())
                .attr("type", "button")
                .text("Скрыть")
                .event(move |_: events::Click| hide())
            })))
        }))
    })
}

/// Предупреждение при неудачном обновлении: оставляем последние успешные данные на экране.
pub(crate) fn stale_data_notice(
    title: &'static str,
    error: String,
    hidden: bool,
    retry: impl Fn() + 'static,
    hide: impl Fn() + 'static,
) -> Dom {
    let description = if hidden {
        "Показаны последние успешно загруженные данные; они могут быть устаревшими.".to_owned()
    } else {
        format!(
            "{error}. Показаны последние успешно загруженные данные; они могут быть устаревшими."
        )
    };
    html!("div", {
        .class(styles::adm_notice())
        .attr("role", "status")
        .style("display", "flex")
        .style("align-items", "center")
        .style("justify-content", "space-between")
        .style("flex-wrap", "wrap")
        .style("gap", "10px")
        .child(html!("div", {
            .style("flex", "1")
            .child(html!("strong", {.text(title)}))
            .child(html!("p", {.style("margin", "4px 0 0").text(&description)}))
        }))
        .child(html!("div", {
            .style("display", "flex")
            .style("gap", "8px")
            .child(html!("button", {
                .class(styles::adm_header_button())
                .attr("type", "button")
                .text("Обновить")
                .event(move |_: events::Click| retry())
            }))
            .apply_if(!hidden, move |b| b.child(html!("button", {
                .class(styles::adm_item_button())
                .attr("type", "button")
                .text("Скрыть")
                .event(move |_: events::Click| hide())
            })))
        }))
    })
}
