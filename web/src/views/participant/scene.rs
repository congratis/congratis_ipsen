//! Сцена: картинка ёлки и кнопки-шары. Шары строятся один раз на `campaign_count`,
//! а состояния (`filled`, `presenting`) приходят сигналами на каждую кнопку.

use super::{own_ornament, progress::progress};
use crate::dialog::{open_dialog, remember_dialog_trigger};
use crate::prelude::*;
use crate::state::AppState;
use crate::styles;
use crate::util::set_note;
use crate::views::ornaments::ornament_positions_in_image;
use crate::views::submission_form::show_form;

pub(super) fn tree_frame(state: &AppState, user: &User) -> Dom {
    let own = own_ornament(user);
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
            .child_signal(state.campaign_count.signal().map(clone!(state => move |count| {
                Some(hotspots(&state, own, count))
            })))
        }))
        .apply(|b| match super::hello::hello(state, user) {
            Some(hello) => b.child(hello),
            None => b,
        })
        .child(progress(state))
    })
}

fn hotspots(state: &AppState, own: Option<i16>, count: usize) -> Dom {
    let points = ornament_positions_in_image(count);
    let dense = points.len() > 20;
    html!("div", {
        .class(styles::hotspots())
        .children(points.iter().enumerate().map(|(index, (x, y))| {
            ornament(state, (index + 1) as i16, (*x, *y), dense, own)
        }))
    })
}

fn ornament(
    state: &AppState,
    number: i16,
    (x, y): (f64, f64),
    dense: bool,
    own: Option<i16>,
) -> Dom {
    let mine = own == Some(number);
    let filled = clone!(state => move || {
        state.greetings.signal_ref(move |list| list.iter().any(|g| g.ornament_number == number)).dedupe()
    });
    let presenting = clone!(state => move || {
        state.presentation.ornament.signal_cloned().map(move |selected| selected == Some(number)).dedupe()
    });
    html!("button", {
        .class(styles::ornament(dense))
        .class_signal(styles::ornament_presenting(), presenting())
        .style_signal("background", filled().map(styles::ornament_bg))
        .style_signal("outline", presenting().map(move |p| {
            if p { Some("3px solid #fff4a8") } else if mine { Some("2px solid #fff2b0") } else { None }
        }))
        .style_signal("outline-offset", presenting().map(move |p| {
            if p { Some("4px") } else if mine { Some("3px") } else { None }
        }))
        .style_signal("filter", presenting().map(|p| p.then_some("brightness(1.35)")))
        .style_signal("z-index", presenting().map(|p| p.then_some("5")))
        .style("left", &format!("{x}%"))
        .style("top", &format!("{y}%"))
        .attr("aria-label", &format!("Шар номер {number}"))
        .attr("data-testid", &format!("ornament-{number}"))
        .attr("tabindex", "0")
        .attr("data-dense", if dense { "true" } else { "false" })
        .attr_signal("data-filled", filled().map(|value| if value { "true" } else { "false" }))
        .attr_signal("data-presenting", presenting().map(|value| if value { "true" } else { "false" }))
        .text(&number.to_string())
        .event(clone!(state => move |event: events::Click| {
            let greeting = state.greetings.lock_ref().iter().find(|g| g.ornament_number == number).cloned();
            if let Some(greeting) = greeting {
                remember_dialog_trigger(&state, &event);
                state.selected.set(Some(greeting));
                open_dialog("greeting-dialog");
            } else if mine {
                remember_dialog_trigger(&state, &event);
                show_form(state.clone());
            } else {
                set_note(&state, "Этот шар пока свободен");
            }
        }))
    })
}

/// Декоративная сцена за слайдами презентации. Камера центрируется на текущем шаре.
pub(super) fn presentation_scene(state: &AppState) -> Dom {
    let count = state.campaign_count.get();
    let points = ornament_positions_in_image(count);
    let positions = points.clone();
    let camera = state
        .presentation
        .ornament
        .signal_cloned()
        .map(move |selected| {
            let (x, y, zoom) = selected
                .and_then(|number| positions.get(number.saturating_sub(1) as usize).copied())
                .map(|(x, y)| (x, y, 2.15))
                .unwrap_or((50.0, 50.0, 1.0));
            format!("translate(calc(25% - {x}%), calc(50% - {y}%)) scale({zoom})")
        });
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
            .child(html!("div", {
                .class(styles::hotspots())
                .children(points.iter().enumerate().map(|(index, (x, y))| {
                    let number = (index + 1) as i16;
                    let filled = clone!(state => move || {
                        state.greetings.signal_ref(move |items| {
                            items.iter().any(|greeting| greeting.ornament_number == number)
                        }).dedupe()
                    });
                    let presenting = clone!(state => move || {
                        state.presentation.ornament.signal_cloned()
                            .map(move |selected| selected == Some(number))
                            .dedupe()
                    });
                    html!("span", {
                        .class(styles::ornament(points.len() > 20))
                         .class_signal(styles::ornament_presenting(), presenting())
                        .style("left", &format!("{x}%"))
                        .style("top", &format!("{y}%"))
                        .style_signal("background", filled().map(styles::ornament_bg))
                         .style_signal("outline", presenting().map(|active| active.then_some("3px solid #fff4a8")))
                         .style_signal("outline-offset", presenting().map(|active| active.then_some("5px")))
                         .style_signal("filter", presenting().map(|active| active.then_some("brightness(1.8)")))
                         .style_signal("z-index", presenting().map(|active| active.then_some("8")))
                        .style("pointer-events", "none")
                        .text(&number.to_string())
                    })
                }))
            }))
        }))
    })
}
