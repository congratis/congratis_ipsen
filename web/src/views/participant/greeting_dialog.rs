//! Диалог поздравления с навигацией назад/вперёд.

use crate::dialog::{mount_modal, restore_dialog_focus, DialogClose};
use crate::icons::{icon, Icon};
use crate::models::GreetingItemState;
use crate::prelude::*;
use crate::state::{ActiveDialog, AppState};
use crate::styles;
use crate::views::components::avatar_dom;
use futures_signals::signal::Signal;

#[derive(Clone)]
struct DialogView {
    greeting: GreetingItemState,
    previous: Option<GreetingItemState>,
    next: Option<GreetingItemState>,
    counter: String,
}

fn dialog_view(greetings: &[GreetingItemState], selected: Option<i16>) -> Option<DialogView> {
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

fn dialog_view_signal(state: &AppState) -> impl Signal<Item = Option<DialogView>> {
    let active_dialog = state.active_dialog.clone();
    let greetings = state.greetings.clone();
    map_ref! {
        let selected = active_dialog.signal_ref(|active| match active {
            Some(ActiveDialog::Greeting(number)) => Some(*number),
            _ => None,
        }),
        let greetings = greetings.signal_vec_cloned().to_signal_cloned() =>
            dialog_view(greetings, *selected)
    }
}

pub(super) fn greeting_dialog(state: &AppState) -> impl Signal<Item = Option<Dom>> {
    let state = state.clone();
    state
        .active_dialog
        .signal_ref(|active| matches!(active, Some(ActiveDialog::Greeting(_))))
        .dedupe()
        .map(clone!(state => move |is_open| {
            is_open.then(|| dialog_shell(&state))
        }))
}

/// Корневой dialog и его элементы управления остаются смонтированными при навигации.
fn dialog_shell(state: &AppState) -> Dom {
    html!("dialog", {
        .class(styles::overlay())
        .attr("id", "greeting-dialog")
        .after_inserted(mount_modal)
        .after_removed(clone!(state => move |_| restore_dialog_focus(&state)))
        .event(clone!(state => move |_: DialogClose| {
            if matches!(state.active_dialog.get_cloned(), Some(ActiveDialog::Greeting(_))) {
                state.active_dialog.set(None);
            }
        }))
        .attr("aria-modal", "true")
        .attr("aria-labelledby", "greeting-title")
        .child(dialog_body(state))
    })
}

fn dialog_body(state: &AppState) -> Dom {
    let close_element = Mutable::new(None::<HtmlElement>);
    let return_element = Mutable::new(None::<HtmlElement>);
    let close = clone!(state => move |_: events::Click| {
        state.active_dialog.set(None);
    });
    // Единственное поздравление (своё в фазе написания): листать некуда, навигацию не показываем.
    let has_neighbours = dialog_view_signal(state)
        .map(|view| view.is_some_and(|view| view.previous.is_some() || view.next.is_some()))
        .dedupe();

    html!("section", {
        .class(styles::dialog_box())
        .child(crate::dialog::focus_sentinel(clone!(return_element => move || {
            if let Some(element) = return_element.get_cloned() {
                let _ = element.focus();
            }
        })))
        .child(html!("button", {
            .class(styles::close())
            .attr("type", "button")
            .attr("aria-label", "Закрыть поздравление")
            .after_inserted(clone!(close_element => move |element| close_element.set(Some(element))))
            .text("×")
            .event(close.clone())
        }))
        .child(html!("div", {.class(styles::kicker()).text("CHRISTMAS WISH")}))
        .child_signal(dialog_view_signal(state).map(|view| {
            view.map(|view| html!("div", {
                .class(styles::greeting_content())
                .child_signal(map_ref! {
                    let surname = view.greeting.surname.signal_cloned(),
                    let first_name = view.greeting.first_name.signal_cloned(),
                    let avatar = view.greeting.avatar_url.signal_cloned() =>
                        Some(avatar_dom(surname, first_name, avatar.clone()))
                })
                .child(html!("h2", {
                    .class(styles::dialog_title())
                    .attr("id", "greeting-title")
                    .attr("tabindex", "-1")
                    .attr("autofocus", "")
                    .text_signal(view.greeting.display_name.signal_cloned().map(|name| format!("С теплом, {name}")))
                }))
                .child(html!("p", {
                    .class(styles::greeting_message())
                    .attr("data-testid", "greeting-message")
                    .text_signal(view.greeting.message.signal_cloned())
                }))
            }))
        }))
        .child_signal(has_neighbours.map(clone!(state => move |has_neighbours| {
            has_neighbours.then(|| navigation(&state))
        })))
        .child(html!("button", {
            .class(styles::primary())
            .attr("type", "button")
            .text("Вернуться к ёлке")
            .after_inserted(clone!(return_element => move |element| return_element.set(Some(element))))
            .event(close)
        }))
        .child(crate::dialog::focus_sentinel(clone!(close_element => move || {
            if let Some(element) = close_element.get_cloned() {
                let _ = element.focus();
            }
        })))
    })
}

/// Кнопки «Назад»/«Вперёд» и счётчик; монтируются только если есть соседние поздравления.
fn navigation(state: &AppState) -> Dom {
    let previous_state = state.clone();
    let next_state = state.clone();
    html!("div", {
        .class(styles::greeting_navigation())
        .child(html!("button", {
            .class(styles::nav_secondary_dialog())
            .attr("type", "button")
            .attr("aria-label", "Предыдущее поздравление")
            .prop_signal("disabled", dialog_view_signal(state).map(|view| {
                view.is_none_or(|view| view.previous.is_none())
            }))
            .child(icon(Icon::Prev))
            .child(html!("span", {.text("Назад")}))
            .event(move |_: events::Click| navigate_greeting(&previous_state, false))
        }))
        .child(html!("span", {
            .class(styles::greeting_counter())
            .text_signal(dialog_view_signal(state).map(|view| {
                view.map(|view| view.counter).unwrap_or_default()
            }))
        }))
        .child(html!("button", {
            .class(styles::nav_secondary_dialog())
            .attr("type", "button")
            .attr("aria-label", "Следующее поздравление")
            .prop_signal("disabled", dialog_view_signal(state).map(|view| {
                view.is_none_or(|view| view.next.is_none())
            }))
            .child(icon(Icon::Next))
            .child(html!("span", {.text("Вперёд")}))
            .event(move |_: events::Click| navigate_greeting(&next_state, true))
        }))
    })
}

fn navigate_greeting(state: &AppState, next: bool) {
    let selected = match state.active_dialog.get_cloned() {
        Some(ActiveDialog::Greeting(number)) => Some(number),
        _ => None,
    };
    let greetings = state.greetings.lock_ref();
    let Some(index) = selected.and_then(|number| {
        greetings
            .iter()
            .position(|item| item.ornament_number == number)
    }) else {
        return;
    };
    let target = if next {
        greetings.get(index + 1)
    } else {
        index
            .checked_sub(1)
            .and_then(|previous| greetings.get(previous))
    };
    if let Some(greeting) = target {
        state
            .active_dialog
            .set(Some(ActiveDialog::Greeting(greeting.ornament_number)));
    }
}

#[cfg(test)]
mod tests {
    use super::dialog_view;
    use crate::models::GreetingItemState;
    use congratis_api_types::greetings::Greeting;

    fn greeting(number: i16) -> GreetingItemState {
        GreetingItemState::new(&Greeting {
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
        })
    }

    #[test]
    fn dialog_view_tracks_navigation_and_counter_after_list_changes() {
        let initial = vec![greeting(2), greeting(4), greeting(6)];
        let view = dialog_view(&initial, Some(4)).unwrap();
        assert_eq!(view.greeting.ornament_number, 4);
        assert_eq!(view.previous.unwrap().ornament_number, 2);
        assert_eq!(view.next.unwrap().ornament_number, 6);
        assert_eq!(view.counter, "Поздравление 2 из 3");

        let updated = vec![greeting(1), greeting(2), greeting(4), greeting(6)];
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
