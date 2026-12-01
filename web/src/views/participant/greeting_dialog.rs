//! Диалог поздравления с навигацией назад/вперёд.

use crate::dialog::{open_dialog, restore_dialog_focus};
use crate::icons::{icon, Icon};
use crate::prelude::*;
use crate::state::AppState;
use crate::styles;
use crate::views::components::avatar_dom;
use futures_signals::signal::Signal;

pub(super) fn greeting_dialog(state: &AppState) -> impl Signal<Item = Option<Dom>> {
    let state = state.clone();
    state
        .selected
        .signal_cloned()
        .map(clone!(state => move |selected| {
            selected.map(|greeting| dialog(&state, &greeting))
        }))
}

fn dialog(state: &AppState, greeting: &Greeting) -> Dom {
    let ordered = state.greetings.get_cloned();
    let index = ordered
        .iter()
        .position(|item| item.ornament_number == greeting.ornament_number);
    let previous = index
        .and_then(|i| i.checked_sub(1))
        .and_then(|i| ordered.get(i))
        .cloned();
    let next = index.and_then(|i| ordered.get(i + 1)).cloned();
    let counter = index
        .map(|i| format!("Поздравление {} из {}", i + 1, ordered.len()))
        .unwrap_or_default();
    let go_to = |target: Option<Greeting>| -> Option<Box<dyn Fn()>> {
        target.map(|item| {
            let state = state.clone();
            Box::new(move || {
                state.selected.set(Some(item.clone()));
                open_dialog("greeting-dialog");
            }) as Box<dyn Fn()>
        })
    };
    let close = clone!(state => move |_: events::Click| {
        state.selected.set(None);
        restore_dialog_focus(&state);
    });

    html!("dialog", {
        .class(styles::overlay())
        .attr("id", "greeting-dialog")
        .attr("aria-modal", "true")
        .attr("aria-labelledby", "greeting-title")
        .child(html!("section", {
            .class(styles::dialog_box())
            .child(html!("button", {
                .class(styles::close())
                .attr("type", "button")
                .attr("aria-label", "Закрыть поздравление")
                .text("×")
                .event(close.clone())
            }))
            .child(html!("div", {.class(styles::kicker()).text("CHRISTMAS WISH")}))
            .child(avatar_dom(&greeting.surname, &greeting.first_name, greeting.avatar_url.clone()))
            .child(html!("h2", {
                .class(styles::dialog_title())
                .attr("id", "greeting-title")
                .attr("tabindex", "-1")
                .attr("autofocus", "")
                .text(&format!("С теплом, {}", greeting.display_name))
            }))
            .child(html!("p", {.class(styles::greeting_message()).text(&greeting.message)}))
            .child(html!("div", {
                .class(styles::greeting_navigation())
                .child(nav_icon_button(styles::nav_secondary_dialog(), Icon::Prev, "Назад", "Предыдущее поздравление", go_to(previous)))
                .child(html!("span", {.class(styles::greeting_counter()).text(&counter)}))
                .child(nav_icon_button(styles::nav_secondary_dialog(), Icon::Next, "Вперёд", "Следующее поздравление", go_to(next)))
            }))
            .child(html!("button", {
                .class(styles::primary())
                .attr("type", "button")
                .text("Вернуться к ёлке")
                .event(close)
            }))
        }))
    })
}

/// Кнопка навигации с SVG-иконкой и отдельной текстовой подписью.
fn nav_icon_button(
    class: String,
    kind: Icon,
    label: &'static str,
    aria: &'static str,
    on_click: Option<Box<dyn Fn()>>,
) -> Dom {
    let enabled = on_click.is_some();
    html!("button", {
        .class(class)
        .attr("type", "button")
        .attr("aria-label", aria)
        .child(icon(kind))
        .child(html!("span", {
            .text(label)
        }))
        .apply_if(!enabled, |builder| builder.attr("disabled", ""))
        .apply_if(enabled, |builder| builder.event(move |_: events::Click| {
            if let Some(handler) = &on_click {
                handler();
            }
        }))
    })
}
