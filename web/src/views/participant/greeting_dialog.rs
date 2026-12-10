//! Диалог поздравления с навигацией назад/вперёд.

use crate::dialog::{mount_modal, restore_dialog_focus, DialogClose};
use crate::icons::{icon, Icon};
use crate::ids::{dialog_order, GreetingSlot};
use crate::models::GreetingItemState;
use crate::prelude::*;
use crate::state::{ActiveDialog, AppState};
use crate::styles;
use crate::views::components::avatar_dom;
use futures_signals::signal::{Broadcaster, Signal};

#[derive(Clone)]
struct DialogView {
    greeting: GreetingItemState,
    previous: Option<GreetingItemState>,
    next: Option<GreetingItemState>,
    counter: String,
}

/// Порядок обхода диалога: в Voting — по шарам на ёлке (по `id`, одинаково у всех),
/// в остальных фазах — как в списке. Порядок карточек в сайдбаре Voting сессионный
/// и в навигации диалога не участвует.
fn navigation_order(greetings: &[GreetingItemState], voting: bool) -> Vec<GreetingItemState> {
    dialog_order(voting, greetings, |greeting| greeting.id.as_str())
}

fn dialog_view(order: &[GreetingItemState], selected: Option<GreetingSlot>) -> Option<DialogView> {
    let slot = selected?;
    let index = order.iter().position(|item| item.slot() == slot)?;
    Some(DialogView {
        greeting: order[index].clone(),
        previous: index.checked_sub(1).and_then(|i| order.get(i)).cloned(),
        next: order.get(index + 1).cloned(),
        counter: format!("Поздравление {} из {}", index + 1, order.len()),
    })
}

fn dialog_view_signal(state: &AppState) -> impl Signal<Item = Option<DialogView>> {
    let active_dialog = state.active_dialog.clone();
    let greetings = state.greetings.clone();
    let voting = state.voting_signal();
    map_ref! {
        let selected = active_dialog.signal_ref(|active| match active {
            Some(ActiveDialog::Greeting(slot)) => Some(*slot),
            _ => None,
        }),
        let voting = voting,
        let greetings = greetings.signal_vec_cloned().to_signal_cloned() =>
            dialog_view(&navigation_order(greetings, *voting), *selected)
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
    // Одна подписка на состояние: тело, счётчик и кнопки читают общий вывод.
    let view = dialog_view_signal(state).broadcast();
    // Единственное поздравление (своё в фазе написания): листать некуда, навигацию не показываем.
    let has_neighbours = view
        .signal_ref(|view| {
            view.as_ref()
                .is_some_and(|view| view.previous.is_some() || view.next.is_some())
        })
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
        .child_signal(view.signal_cloned().map(|view| {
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
        .child_signal(has_neighbours.map(clone!(state, view => move |has_neighbours| {
            has_neighbours.then(|| navigation(&state, &view))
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
fn navigation<V>(state: &AppState, view: &Broadcaster<V>) -> Dom
where
    V: Signal<Item = Option<DialogView>> + 'static,
{
    html!("div", {
        .class(styles::greeting_navigation())
        .child(nav_button(
            state,
            view.signal_ref(|view| view.as_ref().and_then(|view| view.previous.clone())),
            "Предыдущее поздравление",
            Icon::Prev,
            "Назад",
        ))
        .child(html!("span", {
            .class(styles::greeting_counter())
            .text_signal(view.signal_ref(|view| {
                view.as_ref().map(|view| view.counter.clone()).unwrap_or_default()
            }))
        }))
        .child(nav_button(
            state,
            view.signal_ref(|view| view.as_ref().and_then(|view| view.next.clone())),
            "Следующее поздравление",
            Icon::Next,
            "Вперёд",
        ))
    })
}

/// Кнопка перехода к соседу: и `disabled`, и цель клика идут из одного сигнала.
fn nav_button<T>(
    state: &AppState,
    target: T,
    aria_label: &'static str,
    glyph: Icon,
    text: &'static str,
) -> Dom
where
    T: Signal<Item = Option<GreetingItemState>> + 'static,
{
    // Зеркало сигнала для синхронного обработчика; живёт вместе с кнопкой.
    let current = Mutable::new(None::<GreetingItemState>);
    html!("button", {
        .future(target.for_each(clone!(current => move |next| {
            current.set(next);
            async {}
        })))
        .class(styles::nav_secondary_dialog())
        .attr("type", "button")
        .attr("aria-label", aria_label)
        .prop_signal("disabled", current.signal_ref(Option::is_none))
        .child(icon(glyph))
        .child(html!("span", {.text(text)}))
        .event(clone!(state => move |_: events::Click| {
            // Слот читается в момент клика: он меняется на месте при смене фазы.
            if let Some(slot) = current.lock_ref().as_ref().map(GreetingItemState::slot) {
                state.active_dialog.set(Some(ActiveDialog::Greeting(slot)));
            }
        }))
    })
}

#[cfg(test)]
mod tests {
    use super::{dialog_view, navigation_order};
    use crate::ids::{CardPos, GreetingSlot, RosterSlot};
    use crate::models::GreetingItemState;
    use congratis_api_types::campaigns::CampaignPhase;
    use congratis_api_types::greetings::Greeting;

    fn greeting_in(phase: CampaignPhase, id: &str, number: i16) -> GreetingItemState {
        GreetingItemState::new(
            &Greeting {
                id: id.to_owned(),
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
            },
            phase,
        )
    }

    fn greeting(number: i16) -> GreetingItemState {
        greeting_in(
            CampaignPhase::Presentation,
            &format!("greeting-{number}"),
            number,
        )
    }

    fn roster(number: i16) -> Option<GreetingSlot> {
        Some(GreetingSlot::Roster(RosterSlot::new(number)))
    }

    fn card(number: i16) -> Option<GreetingSlot> {
        Some(GreetingSlot::Card(CardPos::new(number)))
    }

    #[test]
    fn dialog_view_tracks_navigation_and_counter_after_list_changes() {
        let initial = vec![greeting(2), greeting(4), greeting(6)];
        let view = dialog_view(&initial, roster(4)).unwrap();
        assert_eq!(view.greeting.slot(), roster(4).unwrap());
        assert_eq!(view.previous.unwrap().slot(), roster(2).unwrap());
        assert_eq!(view.next.unwrap().slot(), roster(6).unwrap());
        assert_eq!(view.counter, "Поздравление 2 из 3");

        let updated = vec![greeting(1), greeting(2), greeting(4), greeting(6)];
        let view = dialog_view(&updated, roster(4)).unwrap();
        assert_eq!(view.previous.unwrap().slot(), roster(2).unwrap());
        assert_eq!(view.counter, "Поздравление 3 из 4");
    }

    #[test]
    fn dialog_view_disappears_when_selected_greeting_is_removed() {
        assert!(dialog_view(&[greeting(2)], roster(4)).is_none());
        assert!(dialog_view(&[greeting(2)], None).is_none());
    }

    #[test]
    fn card_and_roster_slot_with_the_same_number_are_not_confused() {
        let list = vec![greeting(3)];
        assert!(dialog_view(&list, card(3)).is_none());
    }

    #[test]
    fn voting_navigation_and_counter_follow_the_tree_not_the_sidebar() {
        // Сайдбар (сессионная перестановка): карточки 1..3 содержат c, a, b.
        let sidebar = vec![
            greeting_in(CampaignPhase::Voting, "c", 1),
            greeting_in(CampaignPhase::Voting, "a", 2),
            greeting_in(CampaignPhase::Voting, "b", 3),
        ];
        let order = navigation_order(&sidebar, true);
        // Открыт шар 1 на ёлке («a», карточка 2): «Назад» нет, «Вперёд» — «b» (карточка 3).
        let view = dialog_view(&order, card(2)).unwrap();
        assert_eq!(view.greeting.id, "a");
        assert!(view.previous.is_none());
        assert_eq!(view.next.unwrap().id, "b");
        assert_eq!(view.counter, "Поздравление 1 из 3");
        // Середина ёлки: «b» — между «a» и «c».
        let view = dialog_view(&order, card(3)).unwrap();
        assert_eq!(view.previous.unwrap().id, "a");
        assert_eq!(view.next.unwrap().id, "c");
        assert_eq!(view.counter, "Поздравление 2 из 3");
    }

    #[test]
    fn voting_navigation_is_identical_for_every_session_permutation() {
        let first = vec![
            greeting_in(CampaignPhase::Voting, "c", 1),
            greeting_in(CampaignPhase::Voting, "a", 2),
            greeting_in(CampaignPhase::Voting, "b", 3),
        ];
        let second = vec![
            greeting_in(CampaignPhase::Voting, "b", 1),
            greeting_in(CampaignPhase::Voting, "c", 2),
            greeting_in(CampaignPhase::Voting, "a", 3),
        ];
        let ids = |items: &[GreetingItemState]| {
            navigation_order(items, true)
                .into_iter()
                .map(|item| item.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&first), ["a", "b", "c"]);
        assert_eq!(ids(&second), ["a", "b", "c"]);
    }

    #[test]
    fn non_voting_navigation_keeps_list_order() {
        let list = vec![greeting(2), greeting(4), greeting(6)];
        let ids = navigation_order(&list, false)
            .into_iter()
            .map(|item| item.id)
            .collect::<Vec<_>>();
        assert_eq!(ids, ["greeting-2", "greeting-4", "greeting-6"]);
    }
}
