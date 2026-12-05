//! Режим презентации: слайды, таймеры, музыка.

use crate::api::get_json;
use crate::dialog::{restore_dialog_focus, SUBMISSION_DIALOG_ID};
use crate::models::LeaderboardEntry;
use crate::prelude::*;
use crate::state::{ActiveDialog, AppState};
use crate::util::set_note;
use gloo_timers::future::TimeoutFuture;
use std::cell::Cell;

/// Императивное состояние таймера и защиты от устаревших async-результатов.
#[derive(Default)]
pub(crate) struct PresentationRuntime {
    pause_revision: Cell<u64>,
    timer_task_started: Cell<bool>,
}

impl PresentationRuntime {
    pub(crate) fn bump_pause_revision(&self) {
        self.pause_revision
            .set(self.pause_revision.get().wrapping_add(1));
    }

    pub(crate) fn pause_revision(&self) -> u64 {
        self.pause_revision.get()
    }

    pub(crate) fn timer_task_started(&self) -> bool {
        self.timer_task_started.get()
    }

    pub(crate) fn mark_timer_task_started(&self) {
        self.timer_task_started.set(true);
    }
}

const PRESENTATION_AUDIO_URL: &str = "/music.mp3";
const MUSIC_UNAVAILABLE_NOTE: &str = "Музыка недоступна — презентация продолжится без звука";

/// Длительность одного слайда: и таймер, и CSS-анимация сегмента берут отсюда.
pub(crate) const SLIDE_MS: u32 = 4000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Layer {
    Greeting,
    Submission,
    AdminDialog(String),
    Presentation { preserves_native_key: bool },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum KeyAction {
    CloseGreeting,
    CloseSubmission,
    TrapFocus(String),
    ExitPresentation,
    Prev,
    Next,
    TogglePause,
    ToggleMute,
    ToggleFullscreen,
}

/// Чистое сопоставление активного слоя и клавиши с действием.
pub(crate) fn key_action(layer: Layer, key: &str) -> Option<KeyAction> {
    use KeyAction::*;
    use Layer::*;

    match (layer, key) {
        (Greeting, "Escape") => Some(CloseGreeting),
        (Greeting, "Tab") => Some(TrapFocus("greeting-dialog".to_owned())),
        (Submission, "Escape") => Some(CloseSubmission),
        (Submission, "Tab") => Some(TrapFocus(SUBMISSION_DIALOG_ID.to_owned())),
        (AdminDialog(id), "Tab") => Some(TrapFocus(id)),
        (
            Presentation {
                preserves_native_key: true,
            },
            _,
        ) => None,
        (Presentation { .. }, "Escape") => Some(ExitPresentation),
        (Presentation { .. }, "ArrowLeft") => Some(Prev),
        (Presentation { .. }, "ArrowRight") => Some(Next),
        (Presentation { .. }, " " | "Spacebar") => Some(TogglePause),
        (Presentation { .. }, "m" | "M") => Some(ToggleMute),
        (Presentation { .. }, "f" | "F") => Some(ToggleFullscreen),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Clock {
    Idle,
    Running { deadline: f64 },
    Paused { remaining: u32 },
}

pub(crate) fn start(now: f64, ms: u32) -> Clock {
    Clock::Running {
        deadline: now + f64::from(ms.max(1)),
    }
}

pub(crate) fn pause(clock: Clock, now: f64) -> Clock {
    match clock {
        Clock::Running { deadline } => Clock::Paused {
            remaining: (deadline - now).ceil().max(0.0) as u32,
        },
        clock => clock,
    }
}

pub(crate) fn resume(clock: Clock, now: f64) -> Clock {
    match clock {
        Clock::Paused { remaining } => start(now, remaining),
        clock => clock,
    }
}

pub(crate) fn remaining(clock: Clock, now: f64) -> u32 {
    match clock {
        Clock::Running { deadline } => (deadline - now).ceil().max(0.0) as u32,
        Clock::Paused { remaining } => remaining,
        Clock::Idle => 0,
    }
}

pub(crate) fn is_paused(clock: Clock) -> bool {
    matches!(clock, Clock::Paused { .. })
}

pub(crate) fn now() -> f64 {
    crate::browser::win()
        .and_then(|window| window.performance())
        .map(|performance| performance.now())
        .unwrap_or(0.0)
}

/// Стабильная идентичность текущего элемента презентации.
/// End — отдельное состояние финального слайда, не зависящее от длины списка.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cursor {
    Greeting(i16),
    End,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Playback {
    pub(crate) cursor: Cursor,
    pub(crate) clock: Clock,
}

fn greater_than(numbers: &[i16], number: i16) -> Option<i16> {
    numbers
        .iter()
        .copied()
        .filter(|&candidate| candidate > number)
        .min()
}

fn less_than(numbers: &[i16], number: i16) -> Option<i16> {
    numbers
        .iter()
        .copied()
        .filter(|&candidate| candidate < number)
        .max()
}

/// Нормализует отсутствующую идентичность до следующего доступного слайда.
pub(crate) fn resolve_numbers(numbers: &[i16], cursor: Cursor) -> Cursor {
    match cursor {
        Cursor::Greeting(number) if !numbers.contains(&number) => next_number(numbers, cursor),
        cursor => cursor,
    }
}

/// Первый слайд в порядке ornament_number, независимо от порядка списка.
pub(crate) fn first_number(numbers: &[i16]) -> Cursor {
    numbers
        .iter()
        .copied()
        .min()
        .map_or(Cursor::End, Cursor::Greeting)
}

/// Следующее поздравление в актуальном порядке; после последнего — финал.
pub(crate) fn next_number(numbers: &[i16], cursor: Cursor) -> Cursor {
    match cursor {
        Cursor::Greeting(number) => {
            greater_than(numbers, number).map_or(Cursor::End, Cursor::Greeting)
        }
        Cursor::End => Cursor::End,
    }
}

/// Предыдущее поздравление; перед первым остаёмся на нём.
pub(crate) fn prev_number(numbers: &[i16], cursor: Cursor) -> Cursor {
    match cursor {
        Cursor::Greeting(number) => less_than(numbers, number).map_or(cursor, Cursor::Greeting),
        Cursor::End => numbers
            .iter()
            .copied()
            .max()
            .map_or(Cursor::End, Cursor::Greeting),
    }
}

/// Позиция для счётчика и прогресса; End равен длине списка.
pub(crate) fn position_numbers(numbers: &[i16], cursor: Cursor) -> usize {
    match cursor {
        Cursor::Greeting(number) => numbers
            .iter()
            .filter(|&&candidate| candidate < number)
            .count(),
        Cursor::End => numbers.len(),
    }
}

// DTO wrappers remain useful for pure domain-facing tests and callers outside the keyed UI.
pub(crate) fn resolve(greetings: &[Greeting], cursor: Cursor) -> Cursor {
    let numbers = greetings
        .iter()
        .map(|item| item.ornament_number)
        .collect::<Vec<_>>();
    resolve_numbers(&numbers, cursor)
}

pub(crate) fn first(greetings: &[Greeting]) -> Cursor {
    let numbers = greetings
        .iter()
        .map(|item| item.ornament_number)
        .collect::<Vec<_>>();
    first_number(&numbers)
}

#[cfg(test)]
pub(crate) fn next(greetings: &[Greeting], cursor: Cursor) -> Cursor {
    let numbers = greetings
        .iter()
        .map(|item| item.ornament_number)
        .collect::<Vec<_>>();
    next_number(&numbers, cursor)
}

#[cfg(test)]
pub(crate) fn prev(greetings: &[Greeting], cursor: Cursor) -> Cursor {
    let numbers = greetings
        .iter()
        .map(|item| item.ornament_number)
        .collect::<Vec<_>>();
    prev_number(&numbers, cursor)
}

#[cfg(test)]
pub(crate) fn position(greetings: &[Greeting], cursor: Cursor) -> usize {
    let numbers = greetings
        .iter()
        .map(|item| item.ornament_number)
        .collect::<Vec<_>>();
    position_numbers(&numbers, cursor)
}

pub(crate) fn toggle_presentation_fullscreen() {
    if let Some(document) = crate::browser::document() {
        if document.fullscreen_element().is_some() {
            document.exit_fullscreen();
        } else if let Some(dialog) =
            crate::browser::element_by_id::<web_sys::Element>("presentation-dialog")
        {
            let _ = dialog.request_fullscreen();
        }
    }
}

/// Возвращает цель таймера только для активного отсчёта.
pub(crate) fn timer_target(active: bool, clock: Clock, cursor: Cursor) -> Option<(Cursor, f64)> {
    match (active, clock, cursor) {
        (true, Clock::Running { deadline }, Cursor::Greeting(_)) => Some((cursor, deadline)),
        _ => None,
    }
}

/// Таймер привязан к ornament_number, а не к позиции в изменяемом списке.
pub(crate) fn start_presentation_timer(state: &AppState) {
    if state.presentation.runtime.timer_task_started() {
        return;
    }
    state.presentation.runtime.mark_timer_task_started();
    let current = state.clone();
    state.app_tasks.clone().spawn(
        map_ref! {
            let active = state.active_dialog.signal_cloned().map(|dialog| dialog == Some(ActiveDialog::Presentation)),
            let playback = state.presentation.playback.signal(),
            let greetings = state.greetings.signal_vec_cloned().to_signal_cloned().map(|items| items.into_iter().map(|item| item.ornament_number).collect::<Vec<_>>()) =>
                timer_target(*active, playback.clock, resolve_numbers(greetings, playback.cursor))
        }
        .dedupe()
        .map_future(|target| async move {
            match target {
                Some((cursor, deadline)) => {
                    let remaining_ms = (deadline - now()).ceil().max(1.0) as u32;
                    TimeoutFuture::new(remaining_ms).await;
                    cursor
                }
                None => std::future::pending::<Cursor>().await,
            }
        })
        .for_each(clone!(current => move |fired_cursor: Option<Cursor>| {
            if let Some(fired_cursor) = fired_cursor {
                let current_cursor = current.presentation.playback.get().cursor;
                let following = {
                    let greetings = current.greetings.lock_ref().iter().map(|item| item.ornament_number).collect::<Vec<_>>();
                    let resolved = resolve_numbers(&greetings, current_cursor);
                    if resolved == fired_cursor {
                        next_number(&greetings, resolved)
                    } else {
                        current_cursor
                    }
                };
                if following != current_cursor {
                    set_presentation_cursor(&current, following);
                }
            }
            async {}
        })),
    );
}

/// Устанавливает стабильную идентичность и обновляет часы одним переходом.
pub(crate) fn set_presentation_cursor(state: &AppState, cursor: Cursor) {
    let playback = state.presentation.playback.get();
    if playback.cursor == cursor {
        return;
    }
    let clock = if !matches!(cursor, Cursor::Greeting(_)) {
        Clock::Idle
    } else {
        match playback.clock {
            Clock::Running { .. } => start(now(), SLIDE_MS),
            Clock::Paused { .. } => Clock::Paused {
                remaining: SLIDE_MS,
            },
            Clock::Idle if state.active_dialog.get_cloned() == Some(ActiveDialog::Presentation) => {
                start(now(), SLIDE_MS)
            }
            Clock::Idle => Clock::Idle,
        }
    };
    state.presentation.playback.set(Playback { cursor, clock });
}
fn step_with(state: &AppState, step: fn(&[i16], Cursor) -> Cursor) {
    let cursor = state.presentation.playback.get().cursor;
    let target = {
        let greetings = state
            .greetings
            .lock_ref()
            .iter()
            .map(|item| item.ornament_number)
            .collect::<Vec<_>>();
        step(&greetings, resolve_numbers(&greetings, cursor))
    };
    if target != cursor {
        set_presentation_cursor(state, target);
    }
}

pub(crate) fn step_prev(state: &AppState) {
    step_with(state, prev_number);
}

pub(crate) fn step_next(state: &AppState) {
    step_with(state, next_number);
}

pub(crate) fn play_presentation_audio(state: AppState) {
    let audio = if let Some(audio) = state.presentation.audio.get_cloned() {
        audio
    } else {
        let Ok(audio) = HtmlAudioElement::new_with_src(PRESENTATION_AUDIO_URL) else {
            state.presentation.music_playing.set(false);
            set_note(&state, MUSIC_UNAVAILABLE_NOTE);
            return;
        };
        audio.set_loop(true);
        audio.set_volume(state.presentation.music_volume.get().clamp(0.0, 1.0));
        audio.set_muted(state.presentation.music_muted.get());
        state.presentation.audio.set(Some(audio.clone()));
        audio
    };

    let pause_revision = state.presentation.runtime.pause_revision();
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
                    // A delayed autoplay rejection must not override a newer
                    // pause/resume action made by the user.
                    if current.presentation.runtime.pause_revision() == pause_revision {
                        let playback = current.presentation.playback.get();
                        current.presentation.playback.set(Playback {
                            clock: pause(playback.clock, now()),
                            ..playback
                        });
                        set_note(
                            &current,
                            "Браузер заблокировал автозапуск музыки. Нажми ▶ в панели музыки — презентация продолжится.",
                        );
                    }
                } else {
                    current.presentation.music_playing.set(true);
                }
            });
        }
        Err(_) => {
            state.presentation.audio.set(None);
            state.presentation.music_playing.set(false);
            set_note(&state, MUSIC_UNAVAILABLE_NOTE);
        }
    }
}

pub(crate) fn start_presentation(state: AppState) {
    state.presentation.bump_pause_revision();
    start_presentation_timer(&state);
    state.active_dialog.set(Some(ActiveDialog::Presentation));
    state.leaderboard.set(Vec::new());
    let first_cursor = {
        let greetings = state
            .greetings
            .lock_ref()
            .iter()
            .map(|item| item.ornament_number)
            .collect::<Vec<_>>();
        first_number(&greetings)
    };
    let clock = if matches!(first_cursor, Cursor::Greeting(_)) {
        start(now(), SLIDE_MS)
    } else {
        Clock::Idle
    };
    state.presentation.playback.set(Playback {
        cursor: first_cursor,
        clock,
    });
    let leaderboard_state = state.clone();
    state.session_tasks.clone().spawn(async move {
        if let Ok(entries) = get_json::<Vec<LeaderboardEntry>>("/api/leaderboard").await {
            leaderboard_state.leaderboard.set(entries);
        }
    });
    if state.greetings.lock_ref().is_empty() {
        set_note(&state, "Пока нет опубликованных поздравлений");
    } else {
        play_presentation_audio(state);
    }
}

pub(crate) fn toggle_presentation_pause(state: AppState) {
    state.presentation.bump_pause_revision();
    let playback = state.presentation.playback.get();
    let paused = !is_paused(playback.clock);
    let next_clock = if paused {
        pause(playback.clock, now())
    } else {
        resume(playback.clock, now())
    };
    state.presentation.playback.set(Playback {
        clock: next_clock,
        ..playback
    });
    if paused {
        if let Some(audio) = state.presentation.audio.get_cloned() {
            let _ = audio.pause();
        }
        state.presentation.music_playing.set(false);
    } else {
        play_presentation_audio(state.clone());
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
    state.presentation.bump_pause_revision();
    if let Some(audio) = state.presentation.audio.get_cloned() {
        let _ = audio.pause();
    }
    state.presentation.audio.set(None);
    state.presentation.music_playing.set(false);
    if state.active_dialog.get_cloned() == Some(ActiveDialog::Presentation) {
        state.active_dialog.set(None);
    }
    let playback = state.presentation.playback.get();
    state.presentation.playback.set(Playback {
        clock: Clock::Idle,
        ..playback
    });
    restore_dialog_focus(&state);
}

#[cfg(test)]
mod navigation_tests {
    use super::{key_action, next, position, prev, Cursor, KeyAction, Layer};
    use crate::prelude::Greeting;

    fn greeting(ornament_number: i16) -> Greeting {
        Greeting {
            id: format!("test-greeting-{ornament_number}"),
            ornament_number,
            display_name: "Guest".into(),
            surname: String::new(),
            first_name: String::new(),
            avatar_url: None,
            message: "Hello".into(),
            like_count: 0,
            liked_by_me: false,
            is_mine: false,
            can_like: false,
        }
    }
    use crate::dialog::SUBMISSION_DIALOG_ID;

    #[test]
    fn cursor_navigation_uses_ornament_identity_and_current_order() {
        let greetings = [greeting(1), greeting(3), greeting(5)];

        assert_eq!(next(&greetings, Cursor::Greeting(1)), Cursor::Greeting(3));
        assert_eq!(next(&greetings, Cursor::Greeting(3)), Cursor::Greeting(5));
        assert_eq!(next(&greetings, Cursor::Greeting(5)), Cursor::End);
        assert_eq!(next(&greetings, Cursor::End), Cursor::End);

        assert_eq!(prev(&greetings, Cursor::Greeting(1)), Cursor::Greeting(1));
        assert_eq!(prev(&greetings, Cursor::Greeting(5)), Cursor::Greeting(3));
        assert_eq!(prev(&greetings, Cursor::End), Cursor::Greeting(5));
    }

    #[test]
    fn insertion_before_or_after_cursor_does_not_change_its_identity() {
        let mut greetings = vec![greeting(2), greeting(4), greeting(6)];
        let cursor = Cursor::Greeting(4);

        greetings.insert(0, greeting(1));
        assert_eq!(next(&greetings, cursor), Cursor::Greeting(6));
        assert_eq!(prev(&greetings, cursor), Cursor::Greeting(2));
        assert_eq!(position(&greetings, cursor), 2);

        greetings.push(greeting(8));
        assert_eq!(next(&greetings, cursor), Cursor::Greeting(6));
        assert_eq!(position(&greetings, cursor), 2);
    }

    #[test]
    fn missing_cursor_uses_nearest_greater_for_next_and_insertion_position() {
        let greetings = [greeting(1), greeting(4), greeting(9)];
        let missing = Cursor::Greeting(6);

        assert_eq!(next(&greetings, missing), Cursor::Greeting(9));
        assert_eq!(prev(&greetings, missing), Cursor::Greeting(4));
        assert_eq!(position(&greetings, missing), 2);
        assert_eq!(next(&greetings, Cursor::Greeting(9)), Cursor::End);
    }

    #[test]
    fn first_cursor_uses_lowest_ornament_number_not_vector_order() {
        use super::first;
        assert_eq!(
            first(&[greeting(9), greeting(2), greeting(5)]),
            Cursor::Greeting(2)
        );
        assert_eq!(first(&[]), Cursor::End);
    }

    #[test]
    fn cursor_navigation_handles_empty_lists_and_end() {
        let empty: [Greeting; 0] = [];
        assert_eq!(next(&empty, Cursor::Greeting(3)), Cursor::End);
        assert_eq!(prev(&empty, Cursor::End), Cursor::End);
        assert_eq!(position(&empty, Cursor::End), 0);

        let greetings = [greeting(2), greeting(7)];
        assert_eq!(position(&greetings, Cursor::Greeting(2)), 0);
        assert_eq!(position(&greetings, Cursor::Greeting(7)), 1);
        assert_eq!(position(&greetings, Cursor::End), 2);
    }
    #[test]
    fn timer_target_tracks_only_a_running_slide() {
        use super::{timer_target, Clock};

        let running = Clock::Running { deadline: 4100.0 };
        assert_eq!(timer_target(false, running, Cursor::Greeting(1)), None);
        assert_eq!(
            timer_target(true, Clock::Paused { remaining: 2000 }, Cursor::Greeting(1)),
            None
        );
        assert_eq!(timer_target(true, running, Cursor::End), None);
        assert_eq!(
            timer_target(true, running, Cursor::Greeting(1)),
            Some((Cursor::Greeting(1), 4100.0))
        );
    }
    #[test]
    fn key_action_maps_greeting_and_submission_dialogs() {
        assert_eq!(
            key_action(Layer::Greeting, "Escape"),
            Some(KeyAction::CloseGreeting)
        );
        assert_eq!(
            key_action(Layer::Greeting, "Tab"),
            Some(KeyAction::TrapFocus("greeting-dialog".to_owned()))
        );
        assert_eq!(
            key_action(Layer::Submission, "Escape"),
            Some(KeyAction::CloseSubmission)
        );
        assert_eq!(
            key_action(Layer::Submission, "Tab"),
            Some(KeyAction::TrapFocus(SUBMISSION_DIALOG_ID.to_owned()))
        );
    }

    #[test]
    fn key_action_maps_presentation_controls_and_respects_native_keys() {
        let layer = Layer::Presentation {
            preserves_native_key: false,
        };
        assert_eq!(
            key_action(layer.clone(), "Escape"),
            Some(KeyAction::ExitPresentation)
        );
        assert_eq!(
            key_action(layer.clone(), "ArrowLeft"),
            Some(KeyAction::Prev)
        );
        assert_eq!(
            key_action(layer.clone(), "ArrowRight"),
            Some(KeyAction::Next)
        );
        assert_eq!(key_action(layer.clone(), " "), Some(KeyAction::TogglePause));
        assert_eq!(
            key_action(layer.clone(), "Spacebar"),
            Some(KeyAction::TogglePause)
        );
        assert_eq!(key_action(layer.clone(), "m"), Some(KeyAction::ToggleMute));
        assert_eq!(
            key_action(layer.clone(), "F"),
            Some(KeyAction::ToggleFullscreen)
        );
        assert_eq!(
            key_action(
                Layer::Presentation {
                    preserves_native_key: true
                },
                "ArrowRight"
            ),
            None
        );
        assert_eq!(
            key_action(
                Layer::Presentation {
                    preserves_native_key: true
                },
                "Escape"
            ),
            None
        );
    }
    #[test]
    fn clock_transitions_preserve_remaining_duration() {
        use super::{pause, remaining, resume, start, Clock};

        let running = start(100.0, 4000);
        assert_eq!(running, Clock::Running { deadline: 4100.0 });
        let paused = pause(running, 1600.0);
        assert_eq!(paused, Clock::Paused { remaining: 2500 });
        assert_eq!(remaining(paused, 9000.0), 2500);
        assert_eq!(resume(paused, 9000.0), Clock::Running { deadline: 11500.0 });
    }

    #[test]
    fn resolving_missing_cursor_is_idempotent() {
        use super::resolve;
        let greetings = [greeting(1), greeting(4), greeting(9)];
        let missing = Cursor::Greeting(6);
        let resolved = resolve(&greetings, missing);
        assert_eq!(resolved, Cursor::Greeting(9));
        assert_eq!(resolve(&greetings, resolved), resolved);
        assert_eq!(resolve(&greetings, Cursor::Greeting(10)), Cursor::End);
        assert_eq!(resolve(&[], Cursor::Greeting(2)), Cursor::End);
    }
}
