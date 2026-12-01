//! Полноэкранная презентация: сцена, слайды, контролы с автоскрытием.

mod controls;
mod leaderboard;
mod slide;

use crate::prelude::*;
use crate::presentation::{step_next, step_prev, SLIDE_MS};
use crate::state::AppState;
use crate::styles;
use futures_signals::signal::Signal;

const CONTROLS_HIDE_MS: i32 = 3000;

pub(super) fn presentation_dialog(state: &AppState) -> impl Signal<Item = Option<Dom>> {
    let state = state.clone();
    state
        .presentation
        .active
        .signal()
        .map(clone!(state => move |active| {
            active.then(|| dialog(&state))
        }))
}

fn dialog(state: &AppState) -> Dom {
    let controls_visible = Mutable::new(true);
    let controls_timeout = Rc::new(RefCell::new(None::<i32>));
    schedule_controls_hide(controls_visible.clone(), controls_timeout.clone());

    let reveal = clone!(controls_visible, controls_timeout => move || {
        controls_visible.set(true);
        schedule_controls_hide(controls_visible.clone(), controls_timeout.clone());
    });

    html!("dialog", {
        .class(styles::presentation_overlay())
        .attr("id", "presentation-dialog")
        .attr("data-testid", "presentation-overlay")
        .attr("aria-modal", "true")
        .attr("aria-labelledby", "presentation-title")
        .event(clone!(reveal => move |_: events::MouseMove| reveal()))
        .event(clone!(reveal => move |_: events::TouchStart| reveal()))
        .event(clone!(reveal => move |_: events::KeyDown| reveal()))
        .child(super::scene::presentation_scene(state))
        .child(html!("section", {
            .class(styles::presentation_card())
            .style("--slide-ms", &format!("{SLIDE_MS}ms"))
            .child(controls::tap_zone(true, "Предыдущее поздравление", state, step_prev))
            .child(controls::tap_zone(false, "Следующее поздравление", state, step_next))
            .child_signal(map_ref! {
                let playback = state.presentation.playback.signal(),
                let greetings = state.greetings.signal_cloned() =>
                    (playback.cursor, slide::slide_key(&greetings, playback.cursor))
            }
            .dedupe_cloned()
            .map(clone!(state => move |(cursor, _slide_key)| {
                let heading_was_focused = web_sys::window()
                    .and_then(|window| window.document())
                    .and_then(|document| document.active_element())
                    .is_some_and(|active| active.id() == "presentation-title");
                if heading_was_focused {
                    focus_presentation_heading();
                }
                Some(slide::slide(&state, cursor))
            })))
            .child_signal(controls::footer_controls(state))
        }))
        .child(html!("div", {
            .attr("id", "presentation-controls-overlay")
            .style_signal("opacity", controls_visible.signal().map(|visible| if visible { "1" } else { "0" }))
            .style_signal("visibility", controls_visible.signal().map(|visible| if visible { "visible" } else { "hidden" }))
            .style_signal("pointer-events", controls_visible.signal().map(|visible| if visible { "auto" } else { "none" }))
            .style("transition", "opacity .25s ease")
            .child(controls::exit_control(state))
            .child(html!("div", {
                .class(styles::audio_dock())
                .child(controls::nav_controls(state))
                .child(controls::audio_controls(state))
            }))
        }))
    })
}

fn focus_presentation_heading() {
    if let Some(window) = web_sys::window() {
        let callback = Closure::once_into_js(move || {
            let Some(window) = web_sys::window() else {
                return;
            };
            let callback = Closure::once_into_js(move || {
                if let Some(element) = web_sys::window()
                    .and_then(|window| window.document())
                    .and_then(|document| document.get_element_by_id("presentation-title"))
                    .and_then(|element| element.dyn_into::<HtmlElement>().ok())
                {
                    let _ = element.focus();
                }
            });
            let _ = window.request_animation_frame(callback.unchecked_ref());
        });
        let _ = window.request_animation_frame(callback.unchecked_ref());
    }
}

fn schedule_controls_hide(visible: Mutable<bool>, timeout: Rc<RefCell<Option<i32>>>) {
    if let Some(id) = timeout.borrow_mut().take() {
        if let Some(window) = web_sys::window() {
            window.clear_timeout_with_handle(id);
        }
    }
    let callback = Closure::once_into_js(move || {
        let focused_inside = web_sys::window()
            .and_then(|window| window.document())
            .is_some_and(|document| {
                let active = document.active_element();
                let overlay = document.get_element_by_id("presentation-controls-overlay");
                active
                    .zip(overlay)
                    .is_some_and(|(active, overlay)| overlay.contains(Some(active.as_ref())))
            });
        if !focused_inside {
            visible.set(false);
        }
    });
    if let Some(window) = web_sys::window() {
        if let Ok(id) = window.set_timeout_with_callback_and_timeout_and_arguments_0(
            callback.unchecked_ref(),
            CONTROLS_HIDE_MS,
        ) {
            *timeout.borrow_mut() = Some(id);
        }
    }
}
