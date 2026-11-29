//! Кнопки презентации: тап-зоны, назад/вперёд, звук, «Повторить» / «Вернуться».

use crate::prelude::*;
use crate::presentation::{
    exit_presentation, play_presentation_audio, set_music_volume, set_presentation_index,
    step_next, step_prev, toggle_music_mute, toggle_presentation_pause,
};
use crate::state::AppState;
use crate::styles;
use crate::views::components::nav_button;

pub(super) fn tap_zone(
    prev: bool,
    aria: &'static str,
    state: &AppState,
    step: fn(&AppState),
) -> Dom {
    html!("button", {
        .class(styles::tap_zone(prev))
        .attr("type", "button")
        .attr("aria-label", aria)
        .event(clone!(state => move |_: events::Click| step(&state)))
    })
}

pub(super) fn nav_controls(state: &AppState) -> Dom {
    let step = |state: &AppState, step: fn(&AppState)| -> Option<Box<dyn Fn()>> {
        let state = state.clone();
        Some(Box::new(move || step(&state)))
    };
    html!("div", {
        .class(styles::presentation_controls())
        .attr("data-testid", "presentation-controls")
        .child(nav_button(styles::nav_secondary_presentation(), "← Назад", "Предыдущее поздравление", true, step(state, step_prev)))
        .child(nav_button(styles::nav_secondary_presentation(), "Вперёд →", "Следующее поздравление", false, step(state, step_next)))
    })
}

pub(super) fn audio_controls(state: &AppState) -> Dom {
    html!("div", {
        .class(styles::audio_dock())
        .attr("data-testid", "presentation-audio-controls")
        .child(html!("button", {
            .class(styles::icon_control())
            .attr("type", "button")
            .attr("aria-label", "Пауза или продолжение презентации")
            .text_signal(state.presentation.paused.signal().map(|paused| if paused { "▶" } else { "Ⅱ" }))
            .event(clone!(state => move |_: events::Click| toggle_presentation_pause(state.clone())))
        }))
        .child(html!("button", {
            .class(styles::icon_control())
            .attr("type", "button")
            .attr("aria-label", "Включить или выключить звук")
            .text_signal(state.presentation.music_muted.signal().map(|muted| if muted { "◖×" } else { "◖))" }))
            .event(clone!(state => move |_: events::Click| toggle_music_mute(state.clone())))
        }))
        .child(volume_control(state))
    })
}

fn volume_control(state: &AppState) -> Dom {
    html!("label", {
        .class(styles::volume_control())
        .attr("aria-label", "Громкость")
        .child(html!("span", {.class(styles::volume_icon()).attr("aria-hidden", "true").text("♪")}))
        .child(html!("input", {
            .class(styles::volume_input())
            .attr("type", "range")
            .attr("min", "0")
            .attr("max", "1")
            .attr("step", "0.05")
            .attr("aria-label", "Громкость музыки")
            .prop("value", &state.presentation.music_volume.get().to_string())
            .event(clone!(state => move |event: events::Input| {
                if let Some(input) = event.target().and_then(|t| t.dyn_into::<HtmlInputElement>().ok()) {
                    set_music_volume(&state, input.value_as_number());
                }
            }))
        }))
    })
}

pub(super) fn footer_controls(state: &AppState) -> Dom {
    html!("div", {
        .class(styles::presentation_footer_controls())
        .child(html!("button", {
            .class(styles::nav_secondary_presentation())
            .attr("type", "button")
            .text("Повторить")
            .event(clone!(state => move |_: events::Click| {
                set_presentation_index(&state, 0);
                state.presentation.paused.set(false);
                play_presentation_audio(state.clone());
            }))
        }))
        .child(html!("button", {
            .class(styles::primary())
            .attr("type", "button")
            .text("Вернуться к ёлке")
            .event(clone!(state => move |_: events::Click| exit_presentation(state.clone())))
        }))
    })
}
