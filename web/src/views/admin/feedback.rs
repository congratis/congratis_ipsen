//! Единые пустые состояния и уведомления админки.

use crate::prelude::*;
use crate::state::Remote;
use crate::styles;

pub(crate) fn empty_state(title: &'static str, description: &'static str) -> Dom {
    html!("section", {
        .class(styles::adm_empty_state())
        .child(html!("strong", {.text(title)}))
        .child(html!("p", {.text(description)}))
    })
}

/// Единое уведомление для ошибки первичной загрузки и неудачного обновления снимка.
pub(crate) fn remote_notice<T: 'static>(
    remote: &Remote<T>,
    title: &'static str,
    hidden: &Mutable<bool>,
    retry: impl Fn() + Clone + 'static,
) -> Option<Dom> {
    let (error, stale) = match remote {
        Remote::Loading => return None,
        Remote::Failed(error) => (error.clone(), false),
        Remote::Ready {
            stale_error: Some(error),
            ..
        } => (error.clone(), true),
        Remote::Ready {
            stale_error: None, ..
        } => return None,
    };
    let description = if hidden.get() {
        if stale {
            "Подробности ошибки скрыты. Показаны последние успешно загруженные данные.".to_owned()
        } else {
            "Подробности ошибки скрыты. Повторите загрузку, чтобы получить данные.".to_owned()
        }
    } else if stale {
        format!(
            "{error}. Показаны последние успешно загруженные данные; они могут быть устаревшими."
        )
    } else {
        error
    };
    let hide = hidden.clone();
    Some(html!("section", {
        .class(if stale { styles::adm_notice() } else { styles::adm_empty_state() })
        .attr("role", if stale || hidden.get() { "status" } else { "alert" })
        .child(html!("strong", {.text(title)}))
        .child(html!("p", {.text(&description)}))
        .child(html!("div", {
            .style("display", "flex")
            .style("flex-wrap", "wrap")
            .style("gap", "8px")
            .child(html!("button", {
                .class(styles::adm_header_button())
                .attr("type", "button")
                .text(if stale { "Обновить" } else { "Повторить" })
                .event(move |_: events::Click| retry())
            }))
            .apply_if(!hidden.get(), move |builder| builder.child(html!("button", {
                .class(styles::adm_item_button())
                .attr("type", "button")
                .text("Скрыть")
                .event(move |_: events::Click| hide.set(true))
            })))
        }))
    }))
}
