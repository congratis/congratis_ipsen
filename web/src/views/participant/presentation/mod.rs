//! Полноэкранная презентация: сцена, слайды, контролы с автоскрытием.

mod controls;
mod leaderboard;
mod slide;

use crate::dialog::{mount_modal, remember_dialog_trigger, DialogClose};
use crate::prelude::*;
use crate::presentation::{exit_presentation, start_presentation, step_next, step_prev, SLIDE_MS};
use crate::state::{ActiveDialog, AppState};
use crate::styles;
use futures_signals::signal::Signal;

const CONTROLS_HIDE_MS: i32 = 3000;

/// Событие Fullscreen API всплывает от элемента, который вошёл/вышел из fullscreen.
pub(crate) struct FullscreenChange;

impl dominator::traits::StaticEvent for FullscreenChange {
    const EVENT_TYPE: &'static str = "fullscreenchange";

    fn unchecked_from_event(_: web_sys::Event) -> Self {
        Self
    }
}

/// Стартовый экран участника в фазе Presentation.
pub(super) fn presentation_panel(state: &AppState) -> Dom {
    let count = state
        .greetings
        .signal_vec_cloned()
        .len()
        .map(|count| format!("{count} поздравлений готовы к просмотру"));

    html!("section", {
        .class(styles::feed_section())
        .attr("aria-label", "Финальная презентация")
        .attr("data-testid", "presentation-panel")
        .child(html!("div", {
            .class(styles::eyebrow())
            .text("ВРЕМЯ ВСПОМНИТЬ ДОБРОЕ")
        }))
        .child(html!("h2", {
            .class(styles::dialog_title())
            .text("Истории нашей команды")
        }))
        .child(html!("p", {
            .class(styles::lead())
            .text("Все пожелания собраны. Теперь можно увидеть поздравления целиком, узнать их авторов и вместе завершить нашу новогоднюю историю.")
        }))
        .child(html!("p", {
            .class(styles::muted())
            .attr("data-testid", "presentation-ready-count")
            .text_signal(count)
        }))
        .child(html!("button", {
            .attr("type", "button")
            .attr("data-testid", "presentation-start")
            .class(styles::cta_primary())
            .text("Начать презентацию")
            .event(clone!(state => move |event: events::Click| {
                remember_dialog_trigger(&state, &event);
                start_presentation(state.clone());
            }))
        }))
    })
}

pub(super) fn presentation_dialog(state: &AppState) -> impl Signal<Item = Option<Dom>> {
    let state = state.clone();
    state
        .active_dialog
        .signal_cloned()
        .map(|active| active == Some(ActiveDialog::Presentation))
        .dedupe()
        .map(clone!(state => move |open| open.then(|| dialog(&state))))
}

fn dialog(state: &AppState) -> Dom {
    let activity = Mutable::new(0_u32);
    let focus_inside = Mutable::new(false);

    let reveal = clone!(activity => move || {
        activity.set(activity.get().wrapping_add(1));
    });

    html!("dialog", {
        .class(styles::presentation_overlay())
        .attr("id", "presentation-dialog")
        .after_inserted(clone!(state => move |element: HtmlElement| {
            state.presentation.fullscreen_element.set(Some(element.clone()));
            mount_modal(element);
        }))
        .event(clone!(state => move |_: FullscreenChange| {
            let is_fullscreen = crate::browser::document()
                .and_then(|document| document.fullscreen_element())
                .zip(state.presentation.fullscreen_element.get_cloned())
                .is_some_and(|(active, dialog)| active.is_same_node(Some(dialog.as_ref())));
            state.presentation.is_fullscreen.set(is_fullscreen);
        }))
        .event(clone!(state => move |_: DialogClose| {
            if state.active_dialog.get_cloned() == Some(ActiveDialog::Presentation) {
                exit_presentation(state.clone());
            }
        }))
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
                let ornament_numbers = state.greetings.signal_vec_cloned().to_signal_cloned().map(|items| items.into_iter().map(|item| item.ornament_number).collect::<Vec<_>>()) =>
                    (playback.cursor, slide::slide_identity_key(ornament_numbers, playback.cursor))
            }
            .dedupe_cloned()
            .map(clone!(state => move |(cursor, _slide_key)| {
                let heading_was_focused = crate::browser::active_element()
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
            .style_signal("opacity", controls_visibility_signal(activity.clone(), focus_inside.clone()).map(|visible| if visible { "1" } else { "0" }))
            .style_signal("visibility", controls_visibility_signal(activity.clone(), focus_inside.clone()).map(|visible| if visible { "visible" } else { "hidden" }))
            .style_signal("pointer-events", controls_visibility_signal(activity.clone(), focus_inside.clone()).map(|visible| if visible { "auto" } else { "none" }))
            .style("transition", "opacity .25s ease")
            .event(clone!(focus_inside, activity => move |_: events::FocusIn| {
                focus_inside.set(true);
                activity.set(activity.get().wrapping_add(1));
            }))
            .event(clone!(focus_inside, activity => move |_: events::FocusOut| {
                focus_inside.set(false);
                activity.set(activity.get().wrapping_add(1));
            }))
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
    crate::browser::after_frames(2, || {
        crate::browser::focus_id("presentation-title");
    });
}

/// Видимость контролов выводится из пользовательской активности и фокуса.
/// Новая активность заменяет ожидающий timeout, а фокус внутри панели
/// удерживает её видимой без чтения activeElement или поиска DOM-узлов.
fn controls_visibility_signal(
    activity: Mutable<u32>,
    focus_inside: Mutable<bool>,
) -> impl Signal<Item = bool> {
    map_ref! {
        let activity = activity.signal(),
        let focus_inside = focus_inside.signal() =>
            (*activity, *focus_inside)
    }
    .dedupe_cloned()
    .map_future(|(_, focused)| async move {
        if focused {
            true
        } else {
            gloo_timers::future::TimeoutFuture::new(CONTROLS_HIDE_MS as u32).await;
            false
        }
    })
    .map(|visible| visible.unwrap_or(false))
}
