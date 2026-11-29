//! Режим презентации: слайды, таймеры, музыка.

use crate::api::get_json;
use crate::dialog::restore_dialog_focus;
use crate::models::LeaderboardEntry;
use crate::prelude::*;
use crate::state::AppState;
use crate::util::set_note;

const PRESENTATION_AUDIO_URL: &str = "/music.mp3";

/// Длительность одного слайда: и таймер, и CSS-анимация сегмента берут отсюда.
pub(crate) const SLIDE_MS: i32 = 4000;

pub(crate) fn clear_presentation_timeout(state: &AppState) {
    if let Some(id) = state.presentation.timeout.borrow_mut().take() {
        if let Some(window) = web_sys::window() {
            window.clear_timeout_with_handle(id);
        }
    }
}
fn schedule_presentation_timeout(state: &AppState) {
    clear_presentation_timeout(state);
    if !state.presentation.active.get() || state.presentation.paused.get() {
        return;
    }
    let index = state.presentation.index.get();
    if index >= state.greetings.lock_ref().len() {
        return;
    }
    let current = state.clone();
    let callback = Closure::once_into_js(move || {
        if !current.presentation.active.get() || current.presentation.paused.get() {
            return;
        }
        let next = current.presentation.index.get().saturating_add(1);
        set_presentation_index(&current, next);
    });
    if let Some(window) = web_sys::window() {
        if let Ok(id) = window.set_timeout_with_callback_and_timeout_and_arguments_0(
            callback.unchecked_ref(),
            SLIDE_MS,
        ) {
            *state.presentation.timeout.borrow_mut() = Some(id);
        }
    }
}
pub(crate) fn set_presentation_index(state: &AppState, index: usize) {
    let greetings = state.greetings.get_cloned();
    let index = index.min(greetings.len());
    state.presentation.index.set(index);
    state.presentation.ornament.set(
        greetings
            .get(index)
            .map(|greeting| greeting.ornament_number),
    );
    schedule_presentation_timeout(state);
}

pub(crate) fn step_prev(state: &AppState) {
    let current = state.presentation.index.get();
    if current > 0 {
        set_presentation_index(state, current - 1);
    }
}

pub(crate) fn step_next(state: &AppState) {
    let current = state.presentation.index.get();
    let total = state.greetings.lock_ref().len();
    if current < total {
        set_presentation_index(state, current + 1);
    }
}

pub(crate) fn play_presentation_audio(state: AppState) {
    let audio = match state.presentation.audio.get_cloned() {
        Some(audio) => audio,
        None => match HtmlAudioElement::new_with_src(PRESENTATION_AUDIO_URL) {
            Ok(audio) => {
                audio.set_loop(true);
                audio.set_volume(state.presentation.music_volume.get().clamp(0.0, 1.0));
                audio.set_muted(state.presentation.music_muted.get());
                state.presentation.audio.set(Some(audio.clone()));
                audio
            }
            Err(_) => {
                state.presentation.music_playing.set(false);
                set_note(
                    &state,
                    "Музыка недоступна — презентация продолжится без звука",
                );
                return;
            }
        },
    };

    match audio.play() {
        Ok(promise) => {
            let current = state.clone();
            spawn_local(async move {
                if JsFuture::from(promise).await.is_err() {
                    if let Some(audio) = current.presentation.audio.get_cloned() {
                        let _ = audio.pause();
                    }
                    current.presentation.audio.set(None);
                    current.presentation.music_playing.set(false);
                    set_note(&current, "Браузер заблокировал автозапуск музыки. Нажми ▶ в панели музыки — презентация продолжится.");
                } else {
                    current.presentation.music_playing.set(true);
                }
            });
        }
        Err(_) => {
            state.presentation.audio.set(None);
            state.presentation.music_playing.set(false);
            set_note(
                &state,
                "Музыка недоступна — презентация продолжится без звука",
            );
        }
    }
}

pub(crate) fn start_presentation(state: AppState) {
    state.presentation.active.set(true);
    state.presentation.paused.set(false);
    state.leaderboard.set(Vec::new());
    set_presentation_index(&state, 0);
    let leaderboard_state = state.clone();
    spawn_local(async move {
        if let Ok(entries) = get_json::<Vec<LeaderboardEntry>>("/api/leaderboard").await {
            leaderboard_state.leaderboard.set(entries);
        }
    });
    if state.greetings.get_cloned().is_empty() {
        set_note(&state, "Пока нет опубликованных поздравлений");
    } else {
        play_presentation_audio(state);
    }
}

pub(crate) fn toggle_presentation_pause(state: AppState) {
    let paused = !state.presentation.paused.get();
    state.presentation.paused.set(paused);
    if paused {
        clear_presentation_timeout(&state);
        if let Some(audio) = state.presentation.audio.get_cloned() {
            let _ = audio.pause();
        }
        state.presentation.music_playing.set(false);
    } else {
        play_presentation_audio(state.clone());
        schedule_presentation_timeout(&state);
    }
}

pub(crate) fn toggle_music_mute(state: AppState) {
    let muted = !state.presentation.music_muted.get();
    state.presentation.music_muted.set(muted);
    if let Some(audio) = state.presentation.audio.get_cloned() {
        audio.set_muted(muted);
    }
}

pub(crate) fn set_music_volume(state: &AppState, volume: f64) {
    let volume = volume.clamp(0.0, 1.0);
    state.presentation.music_volume.set(volume);
    if let Some(audio) = state.presentation.audio.get_cloned() {
        audio.set_volume(volume);
    }
}

pub(crate) fn exit_presentation(state: AppState) {
    clear_presentation_timeout(&state);
    if let Some(audio) = state.presentation.audio.get_cloned() {
        let _ = audio.pause();
    }
    state.presentation.audio.set(None);
    state.presentation.music_playing.set(false);
    state.presentation.active.set(false);
    state.presentation.paused.set(false);
    state.presentation.ornament.set(None);
    restore_dialog_focus(&state);
}
