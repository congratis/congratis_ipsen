//! Диалог поздравления с навигацией назад/вперёд.

use crate::dialog::restore_dialog_focus;
use crate::icons::{icon, Icon};
use crate::prelude::*;
use crate::state::AppState;
use crate::styles;
use crate::views::components::avatar_dom;
use futures_signals::signal::Signal;

#[derive(Clone)]
struct DialogView {
    greeting: Greeting,
    previous: Option<Greeting>,
    next: Option<Greeting>,
    counter: String,
}

fn dialog_view(greetings: &[Greeting], selected: Option<i16>) -> Option<DialogView> {
    let number = selected?;
    let index = greetings
        .iter()
        .position(|item| item.ornament_number == number)?;
    Some(DialogView {
        greeting: greetings[index].clone(),
        previous: index.checked_sub(1).and_then(|i| greetings.get(i)).cloned(),
        next: greetings.get(index + 1).cloned(),
        counter: format!("Поздравление {} из {}", index + 1, greetings.len()),
    })
}

pub(super) fn greeting_dialog(state: &AppState) -> impl Signal<Item = Option<Dom>> {
    let state = state.clone();
    state
        .selected
        .signal_ref(|selected| selected.is_some())
        .dedupe()
        .map(clone!(state => move |is_open| {
            is_open.then(|| dialog_shell(&state))
        }))
}

/// Корневой dialog создаётся только при открытии; изменения списка обновляют его содержимое.
fn dialog_shell(state: &AppState) -> Dom {
    html!("dialog", {
        .class(styles::overlay())
        .attr("id", "greeting-dialog")
        .attr("aria-modal", "true")
        .attr("aria-labelledby", "greeting-title")
        .child_signal(map_ref! {
            let selected = state.selected.signal_cloned(),
            let greetings = state.greetings.signal_cloned() =>
                dialog_view(greetings, selected.as_ref().map(|item| item.ornament_number))
        }
        .map(clone!(state => move |view| {
            view.map(|view| dialog_body(&state, view))
        })))
    })
}

fn dialog_body(state: &AppState, view: DialogView) -> Dom {
    let close = clone!(state => move |_: events::Click| {
        state.selected.set(None);
        restore_dialog_focus(&state);
    });
    let go_to = clone!(state => move |target: Option<Greeting>| {
        if let Some(item) = target {
            state.selected.set(Some(item));
        }
    });
    html!("section", {
        .class(styles::dialog_box())
        .child(html!("button", {
            .class(styles::close())
            .attr("type", "button")
            .attr("aria-label", "Закрыть поздравление")
            .text("×")
            .event(close.clone())
        }))
        .child(html!("div", {.class(styles::kicker()).text("CHRISTMAS WISH")}))
        .child(avatar_dom(&view.greeting.surname, &view.greeting.first_name, view.greeting.avatar_url.clone()))
        .child(html!("h2", {
            .class(styles::dialog_title())
            .attr("id", "greeting-title")
            .attr("tabindex", "-1")
            .attr("autofocus", "")
            .text(&format!("С теплом, {}", view.greeting.display_name))
        }))
        .child(html!("p", {.class(styles::greeting_message()).text(&view.greeting.message)}))
        .child(html!("div", {
            .class(styles::greeting_navigation())
            .child(nav_icon_button(styles::nav_secondary_dialog(), Icon::Prev, "Назад", "Предыдущее поздравление", view.previous, go_to.clone()))
            .child(html!("span", {.class(styles::greeting_counter()).text(&view.counter)}))
            .child(nav_icon_button(styles::nav_secondary_dialog(), Icon::Next, "Вперёд", "Следующее поздравление", view.next, go_to)))
        }))
        .child(html!("button", {
            .class(styles::primary())
            .attr("type", "button")
            .text("Вернуться к ёлке")
            .event(close)
        }))
    })
}

/// Кнопка навигации с SVG-иконкой и отдельной текстовой подписью.
fn nav_icon_button(
    class: String,
    kind: Icon,
    label: &'static str,
    aria: &'static str,
    target: Option<Greeting>,
    navigate: impl Fn(Option<Greeting>) + 'static,
) -> Dom {
    html!("button", {
        .class(class)
        .attr("type", "button")
        .attr("aria-label", aria)
        .child(icon(kind))
        .child(html!("span", {.text(label)}))
        .apply_if(target.is_none(), |builder| builder.attr("disabled", ""))
        .apply_if(target.is_some(), |builder| builder.event(move |_: events::Click| {
            navigate(target.clone());
        }))
    })
}

#[cfg(test)]
mod tests {
    use super::dialog_view;
    use congratis_api_types::greetings::Greeting;

    fn greeting(number: i16) -> Greeting {
        Greeting {
            id: format!("greeting-{number}"),
            ornament_number: number,
            display_name: format!("Guest {number}"),
            surname: String::new(),
            first_name: String::new(),
            avatar_url: None,
            message: format!("Message {number}"),
            like_count: 0,
            liked_by_me: false,
            is_mine: false,
            can_like: false,
        }
    }

    #[test]
    fn dialog_view_tracks_navigation_and_counter_after_list_changes() {
        let initial = [greeting(2), greeting(4), greeting(6)];
        let view = dialog_view(&initial, Some(4)).unwrap();
        assert_eq!(view.greeting.ornament_number, 4);
        assert_eq!(view.previous.unwrap().ornament_number, 2);
        assert_eq!(view.next.unwrap().ornament_number, 6);
        assert_eq!(view.counter, "Поздравление 2 из 3");

        let updated = [greeting(1), greeting(2), greeting(4), greeting(6)];
        let view = dialog_view(&updated, Some(4)).unwrap();
        assert_eq!(view.previous.unwrap().ornament_number, 2);
        assert_eq!(view.counter, "Поздравление 3 из 4");
    }

    #[test]
    fn dialog_view_disappears_when_selected_greeting_is_removed() {
        assert!(dialog_view(&[greeting(2)], Some(4)).is_none());
        assert!(dialog_view(&[greeting(2)], None).is_none());
    }
}
