//! Сцена: картинка ёлки и кнопки-шары. Шары строятся один раз на `campaign_count`,
//! а состояния (`filled`, `presenting`) приходят сигналами на каждую кнопку.

use super::{own_ornament, progress::progress};
use crate::dialog::remember_dialog_trigger;
use futures_signals::signal::{Broadcaster, Signal};
use crate::prelude::*;
use crate::state::{ActiveDialog, AppState};
use crate::styles;
use crate::util::set_note;
use crate::views::ornaments::ornament_positions_in_image;
use crate::views::submission_form::show_form;

pub(super) fn tree_frame(state: &AppState, user: &User) -> Dom {
    let fallback_own = own_ornament(user);
    let own_greeting = state
        .greetings
        .signal_vec_cloned()
        .filter_signal_cloned(|greeting| greeting.is_mine.signal())
        .to_signal_cloned()
        .map(|items| items.first().map(|greeting| greeting.ornament_number));
    let own = map_ref! {
        let own_greeting = own_greeting,
        let projection = state.greetings_projection.signal_cloned() => {
            if matches!(
                projection,
                Some(congratis_api_types::greetings::GreetingsResponse::Voting { .. })
            ) {
                *own_greeting
            } else {
                fallback_own
            }
        }
    };
    let voting = state
        .greetings_projection
        .signal_cloned()
        .map(|projection| {
            matches!(
                projection,
                Some(congratis_api_types::greetings::GreetingsResponse::Voting { .. })
            )
        });
    let voting_for_legend = state
        .greetings_projection
        .signal_cloned()
        .map(|projection| {
            matches!(
                projection,
                Some(congratis_api_types::greetings::GreetingsResponse::Voting { .. })
            )
        });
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
            .child_signal(map_ref! {
                let count = state.campaign_count.signal(),
                let own = own,
                let voting = voting => (*count, *own, *voting)
            }.map(clone!(state => move |(count, own, voting)| {
                Some(hotspots(&state, own, count, voting))
            })))
        }))
        .apply(|b| match super::hello::hello(state, user) {
            Some(hello) => b.child(hello),
            None => b,
        })
        .child(progress(state))
        .child_signal(voting_for_legend.map(|voting| Some(scene_legend(voting))))
    })
}

fn hotspots(state: &AppState, own: Option<i16>, count: usize, voting: bool) -> Dom {
    let points = ornament_positions_in_image(count);
    let dense = points.len() > 20;
    // Build the expensive greetings/playback projection once for the whole tree.
    let presenting = state
        .presentation
        .ornament_signal(&state.greetings, &state.active_dialog)
        .broadcast();
    html!("div", {
        .class(styles::hotspots())
        .children(points.iter().enumerate().map(|(index, (x, y))| {
            ornament(
                state,
                (index + 1) as i16,
                (*x, *y),
                dense,
                own,
                voting,
                &presenting,
            )
        }))
    })
}

fn ornament(
    state: &AppState,
    number: i16,
    (x, y): (f64, f64),
    dense: bool,
    own: Option<i16>,
    voting: bool,
    selected_ornament: &Broadcaster<impl Signal<Item = Option<i16>> + 'static>,
) -> Dom {
    let mine = own == Some(number);
    let filled = clone!(state => move || {
        state
            .activity
            .signal_ref(move |items| items.iter().any(|item| item.participant_number == number))
            .dedupe()
    });
    // Fan out the shared selected-ornament value for this button's several DOM
    // bindings without rebuilding the campaign-wide projection.
    let presenting = selected_ornament
        .signal()
        .map(move |selected| selected == Some(number))
        .dedupe()
        .broadcast();
    html!("button", {
        .class(styles::ornament(dense))
        .class_signal(styles::ornament_presenting(), presenting.signal())
        .style_signal("background", filled().map(styles::ornament_bg))
        .style_signal("border", filled().map(|is_filled| {
            if is_filled { "1px solid #fff0bd" } else { "2px dashed #f5d98f" }
        }))
        .style_signal("box-shadow", filled().map(|is_filled| {
            if is_filled {
                "0 0 18px #f5d98f99,inset -6px -7px 9px #0005,inset 4px 4px 7px #ffffff66"
            } else {
                "0 0 8px #e8c77b33"
            }
        }))
        .style_signal("outline", presenting.signal().map(move |p| {
            if p { Some("3px solid #fff4a8") } else if mine { Some("2px solid #fff2b0") } else { None }
        }))
        .style_signal("outline-offset", presenting.signal().map(move |p| {
            if p { Some("4px") } else if mine { Some("3px") } else { None }
        }))
        .style_signal("filter", presenting.signal().map(|p| p.then_some("brightness(1.35)")))
        .style_signal("z-index", presenting.signal().map(|p| p.then_some("5")))
        .style("left", &format!("{x}%"))
        .style("top", &format!("{y}%"))
        .attr_signal("aria-label", filled().map(move |is_filled| {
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
        .attr_signal("data-filled", filled().map(|value| if value { "true" } else { "false" }))
        .attr_signal("data-presenting", presenting.signal().map(|value| if value { "true" } else { "false" }))
        .text_signal(filled().map(move |is_filled| {
            if mine { "вы" } else if is_filled || voting { "" } else { "+" }.to_owned()
        }))
        .event(clone!(state => move |event: events::Click| {
            let has_greeting = state.greetings.lock_ref().iter().any(|g| g.ornament_number == number);
            if has_greeting {
                remember_dialog_trigger(&state, &event);
                state.active_dialog.set(Some(ActiveDialog::Greeting(number)));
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
        .child(item("✦", if voting { "Нажмите на пожелание" } else { "Нажмите на огонёк" }, "display:inline-grid;place-items:center;width:16px;height:16px;border-radius:50%;background:#e8bd65;color:#493414;font-size:10px"))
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
    html!("div", {
        .class(styles::hotspots())
        .children(points.iter().enumerate().map(|(index, (x, y))| {
            let number = (index + 1) as i16;
            let filled = clone!(state => move || {
                state.activity.signal_ref(move |items| {
                    items.iter().any(|item| item.participant_number == number)
                }).dedupe()
            });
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
                .style_signal("background", filled().map(styles::ornament_bg))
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
