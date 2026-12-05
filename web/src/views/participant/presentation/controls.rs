//! Кнопки презентации: навигация, пауза, звук и выход.

use crate::icons::{icon, icon_signal, Icon};
use crate::prelude::*;
use crate::presentation::{
    exit_presentation, first, is_paused, play_presentation_audio, resolve, set_music_volume,
    set_presentation_cursor, step_next, step_prev, toggle_music_mute, toggle_presentation_media,
    toggle_presentation_pause, Cursor,
};
use crate::state::AppState;
use crate::styles;
use futures_signals::signal::Signal;

/// Сохраняет навигацию касанием по краям слайда на узких экранах.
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
    html!("div", {
        .class(styles::presentation_controls())
        .attr("data-testid", "presentation-navigation")
        .child(round_control(Icon::Prev, "Предыдущее поздравление", clone!(state => move || step_prev(&state))))
        .child(html!("button", {
            .class(styles::presentation_round_control())
            .attr("type", "button")
            .attr("data-testid", "presentation-pause")
            .attr_signal("aria-label", state.presentation.playback.signal().map(|playback| { let paused = is_paused(playback.clock);
                if paused { "Продолжить презентацию" } else { "Поставить презентацию на паузу" }
            }))
            .attr_signal("aria-pressed", state.presentation.playback.signal().map(|playback| {
                if is_paused(playback.clock) { "true" } else { "false" }
            }))
            .child(icon_signal(state.presentation.playback.signal().map(|playback| {
                if is_paused(playback.clock) { Icon::Play } else { Icon::Pause }
            })))
            .event(clone!(state => move |_: events::Click| {
                toggle_presentation_pause(state.clone());
            }))
        }))
        .child(round_control(Icon::Next, "Следующее поздравление", clone!(state => move || step_next(&state))))
    })
}

fn round_control(kind: Icon, label: &'static str, action: impl Fn() + 'static) -> Dom {
    html!("button", {
        .class(styles::presentation_round_control())
        .attr("type", "button")
        .attr("aria-label", label)
        .attr("title", label)
        .child(icon(kind))
        .event(move |_: events::Click| action())
    })
}

pub(super) fn audio_controls(state: &AppState) -> Dom {
    html!("div", {
        .class(styles::presentation_audio_controls())
        .attr("data-testid", "presentation-audio-controls")
        .child(html!("button", {
            .class(styles::icon_control())
            .attr("type", "button")
            .attr_signal("aria-label", state.presentation.music_playing.signal().map(|playing| {
                if playing { "Поставить музыку и презентацию на паузу" } else { "Включить музыку и продолжить презентацию" }
            }))
            .attr_signal("title", state.presentation.music_playing.signal().map(|playing| {
                if playing { "Пауза музыки и презентации" } else { "Включить музыку и продолжить" }
            }))
            .attr_signal("aria-pressed", state.presentation.music_playing.signal().map(|playing| if playing { "true" } else { "false" }))
            .child(icon_signal(state.presentation.music_playing.signal().map(|playing| {
                if playing { Icon::Pause } else { Icon::Play }
            })))
            .event(clone!(state => move |_: events::Click| toggle_presentation_media(state.clone())))
        }))
        .child(html!("button", {
            .class(styles::icon_control())
            .attr("type", "button")
            .attr("aria-label", "Включить или выключить звук")
            .attr("title", "Включить или выключить звук")
            .child(icon_signal(state.presentation.music_muted.signal().map(|muted| {
                if muted { Icon::Mute } else { Icon::Volume }
            })))
            .event(clone!(state => move |_: events::Click| toggle_music_mute(state.clone())))
        }))
        .child(volume_control(state))
    })
}

fn volume_control(state: &AppState) -> Dom {
    html!("label", {
        .class(styles::volume_control())
        .attr("aria-label", "Громкость")
        .child(html!("span", {
            .class(styles::volume_icon())
            .attr("aria-hidden", "true")
            .child(icon(Icon::Volume))
        }))
        .child(html!("input", {
            .class(styles::volume_input())
            .attr("type", "range")
            .attr("min", "0")
            .attr("max", "1")
            .attr("step", "0.05")
            .attr("aria-label", "Громкость музыки")
            .attr("title", "Громкость музыки")
            .prop_signal("value", state.presentation.music_volume.signal().map(|volume| volume.to_string()))
            .event(clone!(state => move |event: events::Input| {
                if let Some(input) = event.target().and_then(|target| target.dyn_into::<HtmlInputElement>().ok()) {
                    set_music_volume(&state, input.value_as_number());
                }
            }))
        }))
    })
}

pub(super) fn exit_control(state: &AppState) -> Dom {
    html!("button", {
        .class(styles::presentation_exit_control())
        .attr("type", "button")
        .attr("data-testid", "presentation-exit")
        .attr("aria-label", "Закрыть презентацию и вернуться к ёлке")
        .attr("title", "Вернуться к ёлке")
        .attr("aria-keyshortcuts", "Escape")
        .text("×")
        .event(clone!(state => move |_: events::Click| exit_presentation(state.clone())))
    })
}

pub(super) fn footer_controls(state: &AppState) -> impl Signal<Item = Option<Dom>> {
    let state = state.clone();
    map_ref! {
        let playback = state.presentation.playback.signal(),
        let greetings = state.greetings.signal_vec_cloned().to_signal_cloned().map(|items| items.into_iter().map(|item| item.to_api()).collect::<Vec<_>>()) =>
            (resolve(greetings, playback.cursor) == Cursor::End, !greetings.is_empty())
    }
    .dedupe()
    .map(clone!(state => move |(at_end, has_greetings)| {
        (has_greetings && at_end).then(|| html!("div", {
            .class(styles::presentation_footer_controls())
            .child(html!("button", {
                .class(styles::presentation_repeat_control())
                .attr("type", "button")
                .attr("data-testid", "presentation-repeat")
                .text("↻ Повторить презентацию")
                .event(clone!(state => move |_: events::Click| {
                    let greetings = state.greetings.lock_ref().iter().map(|item| item.to_api()).collect::<Vec<_>>();
                    let first_cursor = first(&greetings);
                    set_presentation_cursor(&state, first_cursor);
                    play_presentation_audio(state.clone());
                }))
            }))
        }))
    }))
}
