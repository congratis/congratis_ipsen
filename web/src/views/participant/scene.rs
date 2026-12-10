//! Сцена: картинка ёлки и кнопки-шары. Шары строятся один раз на `campaign_count`,
//! а состояния (`own`, `voting`, `filled`, `presenting`) приходят на каждую кнопку
//! общими `Broadcaster`-сигналами, поэтому смена фазы или активности DOM не пересобирает.

use super::{own_ornament, progress::progress};
use crate::dialog::remember_dialog_trigger;
use crate::ids::{GreetingSlot, RosterSlot, TreePos};
use crate::prelude::*;
use crate::state::{ActiveDialog, AppState};
use crate::styles;
use crate::util::set_note;
use crate::views::ornaments::ornament_positions_in_image;
use crate::views::submission_form::show_form;
use crate::views::tree_rules::{
    click_intent, greeting_slots_by_pos, is_voting, legend, ornament_text, own_greeting_pos,
    phase_of, ClickFacts, ClickIntent, GreetingRow, Legend, TreeRows,
};
use congratis_api_types::campaigns::CampaignPhase;
use futures_signals::signal::{Broadcaster, Signal};
use std::collections::{BTreeMap, BTreeSet};

/// Чей шар «свой»: в голосовании это шар собственного поздравления, иначе слот участника.
fn own_for(
    voting: bool,
    own_greeting: Option<TreePos>,
    fallback_own: Option<RosterSlot>,
) -> Option<TreePos> {
    if voting {
        own_greeting
    } else {
        fallback_own.map(TreePos::of_roster)
    }
}

/// В Voting заполненные позиции — стабильные анонимные места 1..N.
/// В остальных фазах шар на ёлке — слот участника из activity.
fn filled_number_set(
    voting: bool,
    greeting_count: usize,
    activity_numbers: &[i16],
) -> BTreeSet<TreePos> {
    if voting {
        (1..=greeting_count)
            .filter_map(|number| i16::try_from(number).ok())
            .map(TreePos::new)
            .collect()
    } else {
        activity_numbers
            .iter()
            .map(|number| TreePos::of_roster(RosterSlot::new(*number)))
            .collect()
    }
}

/// Одна реактивная сводка на всё дерево, а не O(n)-проход на каждую кнопку.
fn filled_numbers(
    state: &AppState,
) -> Broadcaster<impl Signal<Item = BTreeSet<TreePos>> + 'static> {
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

/// Срез всех поздравлений в порядке ёлки: одна подписка на ключ и признак «моё» каждого
/// поздравления и одна сортировка на изменение, общие для таблицы шаров и своей позиции.
fn tree_rows(state: &AppState) -> Broadcaster<impl Signal<Item = TreeRows> + 'static> {
    state
        .greetings
        .signal_vec_cloned()
        .map_signal(|greeting| {
            let id = greeting.id.clone();
            map_ref! {
                let slot = greeting.slot_signal(),
                let mine = greeting.is_mine.signal() => GreetingRow {
                    id: id.clone(),
                    slot: *slot,
                    mine: *mine,
                }
            }
        })
        .to_signal_cloned()
        .map(TreeRows::new)
        .dedupe_cloned()
        .broadcast()
}

/// Одна реактивная таблица «шар -> поздравление, которое он открывает» на всё дерево.
/// Пересобирается при смене состава, фазы или ключа любого поздравления.
fn greeting_slots<R, P>(
    rows: &Broadcaster<R>,
    phase: &Broadcaster<P>,
) -> Broadcaster<impl Signal<Item = BTreeMap<TreePos, GreetingSlot>> + 'static>
where
    R: Signal<Item = TreeRows> + 'static,
    P: Signal<Item = Option<CampaignPhase>> + 'static,
{
    let voting = phase
        .signal()
        .map(|phase| phase == Some(CampaignPhase::Voting))
        .dedupe();
    map_ref! {
        let voting = voting,
        let rows = rows.signal_cloned() => greeting_slots_by_pos(*voting, rows)
    }
    .dedupe_cloned()
    .broadcast()
}

/// Общие сигналы сцены, которые раздаются всем шарам.
struct TreeSignals<O: Signal, P: Signal, F: Signal, S: Signal, G: Signal> {
    own: Broadcaster<O>,
    phase: Broadcaster<P>,
    filled: Broadcaster<F>,
    selected: Broadcaster<S>,
    greeting_slots: Broadcaster<G>,
}

pub(super) fn tree_frame(state: &AppState, user: &User) -> Dom {
    let fallback_own = own_ornament(user);
    // Один раз на дерево и легенду: без клонирования всей проекции на каждый сигнал.
    let voting = state
        .greetings_projection
        .signal_ref(is_voting)
        .dedupe()
        .broadcast();
    let phase = state
        .greetings_projection
        .signal_ref(phase_of)
        .dedupe()
        .broadcast();
    let rows = tree_rows(state);
    let own_greeting = rows.signal_ref(own_greeting_pos).dedupe();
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
            .child_signal(state.campaign_count.signal().dedupe().map(clone!(state, own, phase, rows => move |count| {
                Some(hotspots(&state, count, &own, &phase, &rows))
            })))
        }))
        .apply(|b| match super::hello::hello(state, user) {
            Some(hello) => b.child(hello),
            None => b,
        })
        .child(progress(state))
        .child_signal(phase.signal().map(|phase| {
            legend(phase).map(|legend| scene_legend(legend == Legend::Voting))
        }))
    })
}

fn hotspots<O, P, R>(
    state: &AppState,
    count: usize,
    own: &Broadcaster<O>,
    phase: &Broadcaster<P>,
    rows: &Broadcaster<R>,
) -> Dom
where
    O: Signal<Item = Option<TreePos>> + 'static,
    P: Signal<Item = Option<CampaignPhase>> + 'static,
    R: Signal<Item = TreeRows> + 'static,
{
    let points = ornament_positions_in_image(count);
    let dense = points.len() > 20;
    // Build the expensive greetings/playback projection once for the whole tree.
    let selected = state
        .presentation
        .ornament_signal(&state.greetings, &state.active_dialog)
        .map(|slot| slot.map(TreePos::of_roster))
        .broadcast();
    let signals = TreeSignals {
        own: own.clone(),
        phase: phase.clone(),
        filled: filled_numbers(state),
        selected,
        greeting_slots: greeting_slots(rows, phase),
    };
    html!("div", {
        .class(styles::hotspots())
        .children(points.iter().enumerate().map(|(index, (x, y))| {
            ornament(state, tree_pos(index), (*x, *y), dense, &signals)
        }))
    })
}

/// Шар с индексом `index` (с нуля) — это позиция `index + 1` на ёлке.
fn tree_pos(index: usize) -> TreePos {
    TreePos::new(i16::try_from(index + 1).unwrap_or(i16::MAX))
}

fn ornament<O, P, F, S, G>(
    state: &AppState,
    number: TreePos,
    (x, y): (f64, f64),
    dense: bool,
    signals: &TreeSignals<O, P, F, S, G>,
) -> Dom
where
    O: Signal<Item = Option<TreePos>> + 'static,
    P: Signal<Item = Option<CampaignPhase>> + 'static,
    F: Signal<Item = BTreeSet<TreePos>> + 'static,
    S: Signal<Item = Option<TreePos>> + 'static,
    G: Signal<Item = BTreeMap<TreePos, GreetingSlot>> + 'static,
{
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
    // (mine, filled, phase): подпись и текст шара.
    let label = map_ref! {
        let mine = is_mine.signal(),
        let filled = is_filled.signal(),
        let phase = signals.phase.signal() => (*mine, *filled, *phase)
    }
    .dedupe()
    .broadcast();
    // Что сделает клик, — тоже сигнал от тех же общих потоков, что и вид шара.
    // Своих `lock_ref()` и пересчёта `own`/`filled`/`voting` в обработчике больше нет.
    let greeting = signals
        .greeting_slots
        .signal_ref(move |slots| slots.get(&number).copied())
        .dedupe();
    let intent = map_ref! {
        let phase = signals.phase.signal(),
        let mine = is_mine.signal(),
        let filled = is_filled.signal(),
        let greeting = greeting => click_intent(ClickFacts {
            phase: *phase,
            mine: *mine,
            greeting: *greeting,
            activity_filled: *filled,
        })
    }
    .dedupe();
    // Единственная «ячейка» на границе с императивным миром: зеркало сигнала `intent`,
    // живёт ровно столько же, сколько кнопка (`.future` привязан к её DOM-узлу).
    let current_intent = Mutable::new(ClickIntent::Inert);
    html!("button", {
        .future(intent.for_each(clone!(current_intent => move |next| {
            current_intent.set_neq(next);
            async {}
        })))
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
        .style("--halo-delay", &halo_delay(number))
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
        .attr_signal("aria-label", label.signal().map(move |(mine, is_filled, phase)| {
            if mine {
                format!("Ваш шар номер {number}")
            } else if is_filled {
                format!("Шар номер {number} с опубликованным поздравлением")
            } else if phase == Some(CampaignPhase::Writing) {
                format!("Свободный шар номер {number}")
            } else {
                format!("Пустое место номер {number}")
            }
        }))
        .attr("data-testid", &format!("ornament-{number}"))
        .attr("tabindex", "0")
        .attr("data-dense", if dense { "true" } else { "false" })
        .attr_signal("data-filled", is_filled.signal().map(|value| if value { "true" } else { "false" }))
        .attr_signal("data-presenting", presenting.signal().map(|value| if value { "true" } else { "false" }))
        .text_signal(label.signal().map(|(mine, is_filled, phase)| {
            ornament_text(mine, is_filled, phase).to_owned()
        }))
        .event(clone!(state, current_intent => move |event: events::Click| {
            // Только исполнение: решение уже принято чистой `click_intent` в сигнале выше.
            match current_intent.get() {
                ClickIntent::OpenGreeting(slot) => {
                    remember_dialog_trigger(&state, &event);
                    state.active_dialog.set(Some(ActiveDialog::Greeting(slot)));
                }
                ClickIntent::OpenForm => {
                    remember_dialog_trigger(&state, &event);
                    show_form(state.clone());
                }
                ClickIntent::Note(text) => set_note(&state, text),
                ClickIntent::Inert => {}
            }
        }))
    })
}

/// Отрицательная задержка по позиции: шары мерцают вразнобой.
fn halo_delay(position: TreePos) -> String {
    format!("-{}ms", i32::from(position.get()) * 370 % 2400)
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
            ornament_camera(*count, selected.map(TreePos::of_roster))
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

fn ornament_camera(count: usize, selected: Option<TreePos>) -> String {
    let positions = ornament_positions_in_image(count);
    let (x, y, zoom) = selected
        .and_then(|number| {
            positions
                .get(usize::from(number.get().saturating_sub(1).max(0) as u16))
                .copied()
        })
        .map(|(x, y)| (x, y, 2.15))
        .unwrap_or((50.0, 50.0, 1.0));
    format!("translate(calc(25% - {x}%), calc(50% - {y}%)) scale({zoom})")
}

fn presentation_hotspots(state: &AppState, count: usize) -> Dom {
    let points = ornament_positions_in_image(count);
    let selected_ornament = state
        .presentation
        .ornament_signal(&state.greetings, &state.active_dialog)
        .map(|slot| slot.map(TreePos::of_roster))
        .broadcast();
    let filled_set = filled_numbers(state);
    html!("div", {
        .class(styles::hotspots())
        .children(points.iter().enumerate().map(|(index, (x, y))| {
            let number = tree_pos(index);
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
        .style("--halo-delay", &halo_delay(number))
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
    use super::{filled_number_set, own_for};
    use crate::ids::{RosterSlot, TreePos};
    use std::collections::BTreeSet;

    fn tree(numbers: &[i16]) -> BTreeSet<TreePos> {
        numbers.iter().copied().map(TreePos::new).collect()
    }

    #[test]
    fn voting_tree_uses_anonymous_positions_not_roster_numbers() {
        let filled = filled_number_set(true, 3, &[1, 5, 9]);
        assert_eq!(filled, tree(&[1, 2, 3]));
    }

    #[test]
    fn non_voting_tree_keeps_roster_activity_positions() {
        let filled = filled_number_set(false, 3, &[1, 5, 9]);
        assert_eq!(filled, tree(&[1, 5, 9]));
    }

    #[test]
    fn own_ornament_is_the_roster_slot_outside_voting_and_the_greeting_in_voting() {
        let roster = Some(RosterSlot::new(4));
        assert_eq!(
            own_for(false, Some(TreePos::new(2)), roster),
            Some(TreePos::new(4))
        );
        assert_eq!(
            own_for(true, Some(TreePos::new(2)), roster),
            Some(TreePos::new(2))
        );
        assert_eq!(own_for(true, None, roster), None);
    }
}
