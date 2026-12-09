//! Сцена: картинка ёлки и кнопки-шары. Шары строятся один раз на `campaign_count`,
//! а состояния (`own`, `voting`, `filled`, `presenting`) приходят на каждую кнопку
//! общими `Broadcaster`-сигналами, поэтому смена фазы или активности DOM не пересобирает.

use super::{own_ornament, progress::progress};
use crate::dialog::remember_dialog_trigger;
use crate::prelude::*;
use crate::state::{ActiveDialog, AppState};
use crate::styles;
use crate::util::set_note;
use crate::views::ornaments::ornament_positions_in_image;
use crate::views::submission_form::show_form;
use congratis_api_types::greetings::GreetingsResponse;
use futures_signals::signal::{Broadcaster, Signal};
use std::collections::BTreeSet;

fn is_voting(projection: &Option<GreetingsResponse>) -> bool {
    matches!(projection, Some(GreetingsResponse::Voting { .. }))
}

fn is_presentation(projection: &Option<GreetingsResponse>) -> bool {
    matches!(projection, Some(GreetingsResponse::Presentation { .. }))
}

/// Чей шар «свой»: в голосовании это шар собственного поздравления, иначе номер из сессии.
fn own_for(voting: bool, own_greeting: Option<i16>, fallback_own: Option<i16>) -> Option<i16> {
    if voting {
        own_greeting
    } else {
        fallback_own
    }
}

/// Стабильная позиция анонимного пожелания на дереве. ID не зависит от
/// сессионной перестановки карточек; сортировка одинаковая у всех участников.
fn voting_tree_position(greeting_ids: &[String], greeting_id: &str) -> Option<i16> {
    let mut sorted = greeting_ids.iter().map(String::as_str).collect::<Vec<_>>();
    sorted.sort_unstable();
    sorted
        .iter()
        .position(|id| *id == greeting_id)
        .and_then(|index| i16::try_from(index + 1).ok())
}

/// Обратное соответствие: позиция на дереве -> анонимный ID пожелания.
fn voting_tree_greeting_id(greeting_ids: &[String], number: i16) -> Option<&str> {
    let index = usize::try_from(number.checked_sub(1)?).ok()?;
    let mut sorted = greeting_ids.iter().map(String::as_str).collect::<Vec<_>>();
    sorted.sort_unstable();
    sorted.get(index).copied()
}

/// В Voting заполненные позиции — стабильные анонимные места 1..N.
/// В остальных фазах остаются исходные номера участников из activity.
fn filled_number_set(
    voting: bool,
    greeting_count: usize,
    activity_numbers: &[i16],
) -> BTreeSet<i16> {
    if voting {
        (1..=greeting_count)
            .filter_map(|number| i16::try_from(number).ok())
            .collect()
    } else {
        activity_numbers.iter().copied().collect()
    }
}

/// Одна реактивная сводка на всё дерево, а не O(n)-проход на каждую кнопку.
fn filled_numbers(state: &AppState) -> Broadcaster<impl Signal<Item = BTreeSet<i16>> + 'static> {
    let voting = state.greetings_projection.signal_ref(is_voting);
    let greeting_count = state.greetings.signal_vec_cloned().len();
    let activity_numbers = state
        .activity
        .signal_vec_cloned()
        .map(|item| item.participant_number)
        .to_signal_cloned();
    map_ref! {
        let voting = voting,
        let greeting_count = greeting_count,
        let activity_numbers = activity_numbers =>
            filled_number_set(*voting, *greeting_count, activity_numbers)
    }
    .dedupe_cloned()
    .broadcast()
}

/// Общие сигналы сцены, которые раздаются всем шарам.
struct TreeSignals<O: Signal, V: Signal, F: Signal, S: Signal> {
    fallback_own: Option<i16>,
    own: Broadcaster<O>,
    voting: Broadcaster<V>,
    filled: Broadcaster<F>,
    selected: Broadcaster<S>,
}

pub(super) fn tree_frame(state: &AppState, user: &User) -> Dom {
    let fallback_own = own_ornament(user);
    // Один раз на дерево и легенду: без клонирования всей проекции на каждый сигнал.
    let voting = state
        .greetings_projection
        .signal_ref(is_voting)
        .dedupe()
        .broadcast();
    let greetings_for_own = state.greetings.signal_vec_cloned().to_signal_cloned();
    let own_id = state
        .greetings
        .signal_vec_cloned()
        .filter_signal_cloned(|greeting| greeting.is_mine.signal())
        .to_signal_cloned()
        .map(|items| items.first().map(|greeting| greeting.id.clone()));
    let own_greeting = map_ref! {
        let greetings = greetings_for_own,
        let own_id = own_id => {
            let ids = greetings.iter().map(|greeting| greeting.id.clone()).collect::<Vec<_>>();
            own_id.as_ref().and_then(|id| voting_tree_position(&ids, id))
        }
    };
    let own = map_ref! {
        let own_greeting = own_greeting,
        let voting = voting.signal() => own_for(*voting, *own_greeting, fallback_own)
    }
    .dedupe()
    .broadcast();
    html!("div", {
        .class(styles::tree_frame())
        .attr("data-testid", "scene")
        .child(html!("div", {
            .class(styles::scene_world())
            .child(html!("img", {
                .class(styles::tree_art())
                .attr("src", "/christmas-tree.webp")
                .attr("alt", "Иллюстрированная новогодняя ёлка")
            }))
            // Пересборка только при смене числа шаров: фокус кнопок не сбрасывается.
            .child_signal(state.campaign_count.signal().dedupe().map(clone!(state, own, voting => move |count| {
                Some(hotspots(&state, count, fallback_own, &own, &voting))
            })))
        }))
        .apply(|b| match super::hello::hello(state, user) {
            Some(hello) => b.child(hello),
            None => b,
        })
        .child(progress(state))
        .child_signal(voting.signal().map(|voting| Some(scene_legend(voting))))
    })
}

fn hotspots<O, V>(
    state: &AppState,
    count: usize,
    fallback_own: Option<i16>,
    own: &Broadcaster<O>,
    voting: &Broadcaster<V>,
) -> Dom
where
    O: Signal<Item = Option<i16>> + 'static,
    V: Signal<Item = bool> + 'static,
{
    let points = ornament_positions_in_image(count);
    let dense = points.len() > 20;
    // Build the expensive greetings/playback projection once for the whole tree.
    let selected = state
        .presentation
        .ornament_signal(&state.greetings, &state.active_dialog)
        .broadcast();
    let signals = TreeSignals {
        fallback_own,
        own: own.clone(),
        voting: voting.clone(),
        filled: filled_numbers(state),
        selected,
    };
    html!("div", {
        .class(styles::hotspots())
        .children(points.iter().enumerate().map(|(index, (x, y))| {
            ornament(state, (index + 1) as i16, (*x, *y), dense, &signals)
        }))
    })
}

fn ornament<O, V, F, S>(
    state: &AppState,
    number: i16,
    (x, y): (f64, f64),
    dense: bool,
    signals: &TreeSignals<O, V, F, S>,
) -> Dom
where
    O: Signal<Item = Option<i16>> + 'static,
    V: Signal<Item = bool> + 'static,
    F: Signal<Item = BTreeSet<i16>> + 'static,
    S: Signal<Item = Option<i16>> + 'static,
{
    let fallback_own = signals.fallback_own;
    let is_mine = signals
        .own
        .signal()
        .map(move |own| own == Some(number))
        .dedupe()
        .broadcast();
    let is_filled = signals
        .filled
        .signal_ref(move |set| set.contains(&number))
        .dedupe()
        .broadcast();
    // Fan out the shared selected-ornament value for this button's several DOM
    // bindings without rebuilding the campaign-wide projection.
    let presenting = signals
        .selected
        .signal()
        .map(move |selected| selected == Some(number))
        .dedupe()
        .broadcast();
    // (presenting, mine): контур зависит только от этой пары.
    let ring = map_ref! {
        let presenting = presenting.signal(),
        let mine = is_mine.signal() => (*presenting, *mine)
    }
    .dedupe()
    .broadcast();
    // (mine, filled, voting): подпись и текст шара.
    let label = map_ref! {
        let mine = is_mine.signal(),
        let filled = is_filled.signal(),
        let voting = signals.voting.signal() => (*mine, *filled, *voting)
    }
    .dedupe()
    .broadcast();
    html!("button", {
        .prop_signal("disabled", state.greetings_projection.signal_ref(is_presentation))
        .class(styles::ornament(dense))
        .class_signal(styles::ornament_presenting(), presenting.signal())
        .style_signal("background", is_filled.signal().map(styles::ornament_bg))
        .style_signal("border", is_filled.signal().map(|is_filled| {
            if is_filled { "1px solid #fff0bd" } else { "2px dashed #f5d98f" }
        }))
        .style_signal("box-shadow", is_filled.signal().map(|is_filled| {
            if is_filled {
                "0 0 18px #f5d98f99,inset -6px -7px 9px #0005,inset 4px 4px 7px #ffffff66"
            } else {
                "0 0 8px #e8c77b33"
            }
        }))
        .class_signal(styles::ornament_filled_glow(), is_filled.signal())
        .style_signal("outline", ring.signal().map(|(p, mine)| {
            if p { Some("3px solid #fff4a8") } else if mine { Some("2px solid #fff2b0") } else { None }
        }))
        .style_signal("outline-offset", ring.signal().map(|(p, mine)| {
            if p { Some("4px") } else if mine { Some("3px") } else { None }
        }))
        .style_signal("filter", presenting.signal().map(|p| p.then_some("brightness(1.35)")))
        .style_signal("z-index", presenting.signal().map(|p| p.then_some("5")))
        .style("left", &format!("{x}%"))
        .style("top", &format!("{y}%"))
        .attr_signal("aria-label", label.signal().map(move |(mine, is_filled, voting)| {
            if mine {
                format!("Ваш шар номер {number}")
            } else if is_filled {
                format!("Шар номер {number} с опубликованным поздравлением")
            } else if voting {
                format!("Пустое место номер {number}")
            } else {
                format!("Свободный шар номер {number}")
            }
        }))
        .attr("data-testid", &format!("ornament-{number}"))
        .attr("tabindex", "0")
        .attr("data-dense", if dense { "true" } else { "false" })
        .attr_signal("data-filled", is_filled.signal().map(|value| if value { "true" } else { "false" }))
        .attr_signal("data-presenting", presenting.signal().map(|value| if value { "true" } else { "false" }))
        .text_signal(label.signal().map(|(mine, is_filled, voting)| {
            if mine { "вы" } else if is_filled || voting { "" } else { "+" }.to_owned()
        }))
        .event(clone!(state => move |event: events::Click| {
            // В Presentation шары — только визуальная проекция: никакие диалоги
            // и действия участника по клику недоступны.
            if is_presentation(&state.greetings_projection.lock_ref()) {
                return;
            }
            // Граница с императивным миром: актуальный снимок на момент клика,
            // а не значение, замороженное при сборке кнопки.
            let voting = is_voting(&state.greetings_projection.lock_ref());
            let own_greeting = state
                .greetings
                .lock_ref()
                .iter()
                .find(|g| g.is_mine.get())
                .map(|g| g.ornament_number);
            let mine = own_for(voting, own_greeting, fallback_own) == Some(number);
            let greeting_number = {
                let greetings = state.greetings.lock_ref();
                if voting {
                    let ids = greetings.iter().map(|greeting| greeting.id.clone()).collect::<Vec<_>>();
                    voting_tree_greeting_id(&ids, number)
                        .and_then(|id| greetings.iter().find(|greeting| greeting.id == id))
                        .map(|greeting| greeting.ornament_number)
                } else {
                    greetings
                        .iter()
                        .find(|greeting| greeting.ornament_number == number)
                        .map(|greeting| greeting.ornament_number)
                }
            };
            if let Some(greeting_number) = greeting_number {
                remember_dialog_trigger(&state, &event);
                state.active_dialog.set(Some(ActiveDialog::Greeting(greeting_number)));
            } else if mine {
                remember_dialog_trigger(&state, &event);
                show_form(state.clone());
            } else if state.activity.lock_ref().iter().any(|item| item.participant_number == number) {
                set_note(&state, "Поздравление уже отправлено");
            } else if !voting {
                set_note(&state, "Этот шар пока свободен");
            }
        }))
    })
}

/// Короткая легенда поверх сцены: состояние шаров и подсказка о взаимодействии.
fn scene_legend(voting: bool) -> Dom {
    let item = |marker: &'static str, label: &'static str, marker_style: &'static str| {
        html!("span", {
            .style("display", "inline-flex")
            .style("align-items", "center")
            .style("gap", "6px")
            .child(html!("span", {
                .attr("style", marker_style)
                .text(marker)
            }))
            .text(label)
        })
    };
    html!("div", {
        .style("position", "absolute")
        .style("left", "50%")
        .style("bottom", "14px")
        .style("transform", "translateX(-50%)")
        .style("z-index", "4")
        .style("display", "flex")
        .style("align-items", "center")
        .style("justify-content", "center")
        .style("flex-wrap", "wrap")
        .style("gap", "8px 14px")
        .style("width", "max-content")
        .style("max-width", "calc(100% - 20px)")
        .style("padding", "8px 12px")
        .style("border", "1px solid #ffffff30")
        .style("border-radius", "999px")
        .style("background", "#071e19d9")
        .style("backdrop-filter", "blur(8px)")
        .style("color", "var(--cream)")
        .style("font-size", "11px")
        .attr("role", "group")
        .attr("aria-label", "Обозначения на ёлке")
        .child(item("вы", "Ваш шар", "display:inline-grid;place-items:center;min-width:18px;height:18px;padding:0 3px;border:1px solid #fff2b0;border-radius:50%;color:#fff2b0;font-size:9px;font-weight:700"))
        .apply_if(!voting, |builder| builder.child(item("+", "Свободный", "display:inline-grid;place-items:center;width:16px;height:16px;border:2px dashed #f5d98f;border-radius:50%;color:#f5d98f;font-size:12px;line-height:1")))
        .child(item("✦", if voting { "Нажмите на пожелание" } else { "Нажмите на свой шар, чтобы добавить пожелание" }, "display:inline-grid;place-items:center;width:16px;height:16px;border-radius:50%;background:#e8bd65;color:#493414;font-size:10px"))
    })
}

/// Декоративная сцена за слайдами презентации. Камера центрируется на текущем шаре.
pub(super) fn presentation_scene(state: &AppState) -> Dom {
    let camera = map_ref! {
        let count = state.campaign_count.signal(),
        let selected = state.presentation.ornament_signal(&state.greetings, &state.active_dialog) =>
            ornament_camera(*count, *selected)
    };
    html!("div", {
        .class(styles::presentation_scene())
        .attr("aria-hidden", "true")
        .child(html!("div", {
            .class(styles::presentation_scene_world())
            .style_signal("transform", camera)
            .child(html!("img", {
                .class(styles::tree_art())
                .attr("src", "/christmas-tree.webp")
                .attr("alt", "")
            }))
            .child_signal(state.campaign_count.signal().dedupe().map(clone!(state => move |count| {
                Some(presentation_hotspots(&state, count))
            })))
        }))
    })
}

fn ornament_camera(count: usize, selected: Option<i16>) -> String {
    let positions = ornament_positions_in_image(count);
    let (x, y, zoom) = selected
        .and_then(|number| positions.get(number.saturating_sub(1) as usize).copied())
        .map(|(x, y)| (x, y, 2.15))
        .unwrap_or((50.0, 50.0, 1.0));
    format!("translate(calc(25% - {x}%), calc(50% - {y}%)) scale({zoom})")
}

fn presentation_hotspots(state: &AppState, count: usize) -> Dom {
    let points = ornament_positions_in_image(count);
    let selected_ornament = state
        .presentation
        .ornament_signal(&state.greetings, &state.active_dialog)
        .broadcast();
    let filled_set = filled_numbers(state);
    html!("div", {
        .class(styles::hotspots())
        .children(points.iter().enumerate().map(|(index, (x, y))| {
            let number = (index + 1) as i16;
            let is_filled = filled_set
                .signal_ref(move |set| set.contains(&number))
                .dedupe()
                .broadcast();
            let presenting = selected_ornament
                .signal()
                .map(move |selected| selected == Some(number))
                .dedupe()
                .broadcast();
            html!("span", {
                .class(styles::ornament(points.len() > 20))
                .class_signal(styles::ornament_presenting(), presenting.signal())
                .style("left", &format!("{x}%"))
                .style("top", &format!("{y}%"))
                .style_signal("background", is_filled.signal().map(styles::ornament_bg))
                .class_signal(styles::ornament_filled_glow(), is_filled.signal())
                .style_signal("outline", presenting.signal().map(|active| active.then_some("3px solid #fff4a8")))
                .style_signal("outline-offset", presenting.signal().map(|active| active.then_some("5px")))
                .style_signal("filter", presenting.signal().map(|active| active.then_some("brightness(1.8)")))
                .style_signal("z-index", presenting.signal().map(|active| active.then_some("8")))
                .style("pointer-events", "none")
                .text(&number.to_string())
            })
        }))
    })
}

#[cfg(test)]
mod tests {
    use super::{
        filled_number_set, is_presentation, voting_tree_greeting_id, voting_tree_position,
    };
    use congratis_api_types::greetings::GreetingsResponse;
    use std::collections::BTreeSet;

    #[test]
    fn presentation_phase_is_not_interactive() {
        assert!(is_presentation(&Some(GreetingsResponse::Presentation {
            items: Vec::new()
        })));
        assert!(!is_presentation(&Some(GreetingsResponse::Writing {
            items: Vec::new()
        })));
        assert!(!is_presentation(&Some(GreetingsResponse::Voting {
            items: Vec::new()
        })));
        assert!(!is_presentation(&None));
    }

    #[test]
    fn voting_tree_positions_are_stable_and_independent_of_sidebar_order() {
        let first_order = vec![
            "greeting-c".into(),
            "greeting-a".into(),
            "greeting-b".into(),
        ];
        let another_session_order = vec![
            "greeting-b".into(),
            "greeting-c".into(),
            "greeting-a".into(),
        ];
        assert_eq!(voting_tree_position(&first_order, "greeting-a"), Some(1));
        assert_eq!(
            voting_tree_position(&another_session_order, "greeting-a"),
            Some(1)
        );
        assert_eq!(voting_tree_greeting_id(&first_order, 2), Some("greeting-b"));
    }

    #[test]
    fn voting_tree_uses_anonymous_positions_not_roster_numbers() {
        let filled = filled_number_set(true, 3, &[1, 5, 9]);
        assert_eq!(filled, BTreeSet::from([1, 2, 3]));
    }

    #[test]
    fn non_voting_tree_keeps_roster_activity_positions() {
        let filled = filled_number_set(false, 3, &[1, 5, 9]);
        assert_eq!(filled, BTreeSet::from([1, 5, 9]));
    }
}
