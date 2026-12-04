//! Диалоги: фокус-ловушка, возврат фокуса, клавиатура.

use crate::prelude::*;
use crate::presentation::{exit_presentation, key_action, KeyAction, Layer};
use crate::state::AppState;

pub(crate) fn remember_dialog_trigger(state: &AppState, event: &events::Click) {
    let Some(button) = event
        .target()
        .and_then(|target| target.dyn_into::<Element>().ok())
        .and_then(|target| crate::browser::closest_element(&target, "button"))
        .and_then(|button| button.dyn_into::<HtmlElement>().ok())
    else {
        return;
    };
    state.dialog_return_focus.set(Some(button));
}
pub(crate) fn restore_dialog_focus(state: &AppState) {
    let Some(element) = state.dialog_return_focus.get_cloned() else {
        return;
    };
    let current = state.clone();

    // Wait for the closing dialog to be removed and for a newly opened
    // successor dialog to acquire the top layer before restoring focus.
    crate::browser::after_frames(2, move || {
        if crate::browser::document_query_selector("dialog[open]").is_some() {
            return;
        }
        let restored = if crate::browser::document_contains(element.as_ref()) {
            let _ = element.focus();
            crate::browser::active_element()
                .is_some_and(|active| active.is_same_node(Some(element.as_ref())))
        } else {
            false
        };
        if !restored {
            if let Some(fallback) = crate::browser::document_query_selector("main[tabindex='-1']")
                .and_then(|node| node.dyn_into::<HtmlElement>().ok())
            {
                let _ = fallback.focus();
            }
        }
        current.dialog_return_focus.set(None);
    });
}

pub(crate) const SUBMISSION_DIALOG_ID: &str = "submission-dialog";

/// Закрывает нативный диалог и возвращает фокус.
/// Узлом, созданным через `child_signal`, владеет Dominator: ручной `remove()`
/// не вызывает `discard` его слушателей и футур (утечка) и ломает его собственный
/// `remove_child` (NotFoundError). Такие диалоги закрываются сменой состояния,
/// например `close_submission`. Эта функция — для статических диалогов.
pub(crate) fn close_dialog(state: &AppState, dialog_id: &str) {
    if let Some(dialog) = crate::browser::element_by_id::<web_sys::HtmlDialogElement>(dialog_id) {
        if let Ok(dialog) = dialog.dyn_into::<web_sys::HtmlDialogElement>() {
            if dialog.open() {
                dialog.close();
            }
        }
    }
    restore_dialog_focus(state);
}

/// Закрывает форму поздравления: узел удалит `child_signal`, фокус вернётся на кнопку-источник.
pub(crate) fn close_submission(state: &AppState) {
    state.submission.open.set_neq(false);
    state.submission.avatar_read_revision.set(state.submission.avatar_read_revision.get().wrapping_add(1));
    state.submission.notice.set(String::new());
    state.submission_notice_revision.set(state.submission_notice_revision.get().wrapping_add(1));
    restore_dialog_focus(state);
}

/// Нативное событие `close` у `<dialog>`: в Dominator для него нет готового типа.
pub(crate) struct DialogClose;

impl dominator::traits::StaticEvent for DialogClose {
    const EVENT_TYPE: &'static str = "close";

    fn unchecked_from_event(_: web_sys::Event) -> Self {
        Self
    }
}

/// Для `.after_inserted(mount_modal)`: узел уже в DOM, ожидание кадров не нужно.
pub(crate) fn mount_modal(element: HtmlElement) {
    if let Ok(dialog) = element.dyn_into::<web_sys::HtmlDialogElement>() {
        show_and_focus(&dialog);
    }
}

fn focus_first_dialog_control(dialog_id: String) {
    let Some(dialog) = crate::browser::element_by_id::<web_sys::HtmlDialogElement>(&dialog_id)
    else {
        return;
    };
    show_and_focus(&dialog);
}

/// Показывает диалог модально и фокусирует первый контрол.
fn show_and_focus(dialog: &web_sys::HtmlDialogElement) {
    if !dialog.open() {
        let _ = dialog.show_modal();
    }
    // Respect explicit autofocus; otherwise put focus in the primary form
    // field before the close button, then fall back to the first control.
    const PREFERRED: &[&str] = &[
        "[autofocus]",
        "input:not([disabled]):not([type='hidden']),select:not([disabled]),textarea:not([disabled])",
    ];
    let control = PREFERRED
        .iter()
        .find_map(|selector| crate::browser::element_query_selector(dialog.as_ref(), selector))
        .or_else(|| {
            crate::browser::element_query_selector(dialog.as_ref(), dialog_focusable_selector())
        });
    if let Some(control) = control {
        if let Ok(control) = control.dyn_into::<web_sys::HtmlElement>() {
            let _ = control.focus();
        } else {
            let _ = dialog.focus();
        }
    } else {
        let _ = dialog.focus();
    }
}
/// Открывает модально и фокусирует первый контрол диалога после обновления DOM.
pub(crate) fn open_dialog(dialog_id: impl Into<String>) {
    let dialog_id = dialog_id.into();
    // child_signal replaces the dialog node asynchronously; wait two frames so
    // focus/showModal run against the final node, not the node being removed.
    crate::browser::after_frames(2, move || focus_first_dialog_control(dialog_id));
}

static DIALOG_FOCUSABLE_SELECTOR: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
    const VISIBLE: &str = ":not([hidden]):not([aria-hidden='true']):not([inert]):not([hidden] *):not([aria-hidden='true'] *):not([inert] *)";

    [
        "button:not([disabled])",
        "input:not([disabled]):not([type='hidden'])",
        "select:not([disabled])",
        "textarea:not([disabled])",
        "a[href]",
        "summary",
        "[contenteditable='true']",
        "[tabindex]:not([tabindex='-1'])",
    ]
    .iter()
    .map(|selector| format!("{selector}{VISIBLE}"))
    .collect::<Vec<_>>()
    .join(", ")
});

fn dialog_focusable_selector() -> &'static str {
    DIALOG_FOCUSABLE_SELECTOR.as_str()
}

fn html_elements(list: &NodeList) -> Vec<HtmlElement> {
    (0..list.length())
        .filter_map(|i| list.item(i)?.dyn_into().ok())
        .collect()
}

fn same(a: &Element, b: &Element) -> bool {
    a.is_same_node(Some(b.as_ref()))
}

fn trap_dialog_focus(event: &web_sys::KeyboardEvent, dialog_id: &str) -> Option<()> {
    (event.key() == "Tab").then_some(())?;

    let dialog = crate::browser::element_by_id::<web_sys::HtmlDialogElement>(dialog_id)?;
    if !dialog.open() {
        let _ = dialog.show_modal();
    }
    let active = crate::browser::active_element()?;

    let items = html_elements(&crate::browser::element_query_selector_all(
        dialog.as_ref(),
        dialog_focusable_selector(),
    )?);
    let outside = !crate::browser::element_contains(dialog.as_ref(), active.as_ref());

    // Пустой диалог тоже не должен отдавать Tab-фокус за пределы модального окна.
    let (Some(first), Some(last)) = (items.first(), items.last()) else {
        if outside {
            let _ = dialog.focus();
        }
        return Some(());
    };

    // Shift+Tab уходит с первого на последний, Tab — с последнего на первый.
    let (edge, opposite) = if event.shift_key() {
        (first, last)
    } else {
        (last, first)
    };

    let must_wrap = outside || same(&active, dialog.as_ref()) || same(&active, edge);

    if must_wrap {
        event.prevent_default();
        let _ = opposite.focus();
    }
    Some(())
}

fn prevents_default(action: &KeyAction) -> bool {
    !matches!(action, KeyAction::TrapFocus(_))
}

fn apply_key_action(state: &AppState, event: &web_sys::KeyboardEvent, action: KeyAction) {
    if prevents_default(&action) {
        event.prevent_default();
    }
    match action {
        KeyAction::CloseGreeting => {
            state.selected.set(None);
            restore_dialog_focus(state);
        }
        KeyAction::CloseSubmission => {
            close_submission(state);
        }
        KeyAction::CloseDialog(dialog_id) => {
            close_dialog(state, &dialog_id);
        }
        KeyAction::TrapFocus(dialog_id) => {
            trap_dialog_focus(event, &dialog_id);
        }
        KeyAction::ExitPresentation => {
            exit_presentation(state.clone());
        }
        KeyAction::Prev => {
            crate::presentation::step_prev(state);
        }
        KeyAction::Next => {
            crate::presentation::step_next(state);
        }
        KeyAction::TogglePause => {
            crate::presentation::toggle_presentation_pause(state.clone());
        }
        KeyAction::ToggleMute => {
            crate::presentation::toggle_music_mute(state.clone());
        }
        KeyAction::ToggleFullscreen => {
            crate::presentation::toggle_presentation_fullscreen();
        }
    }
}

#[cfg(test)]
mod keyboard_layer_tests {
    use super::modal_layer;
    use crate::presentation::Layer;

    #[test]
    fn greeting_layer_has_priority_over_submission() {
        assert_eq!(modal_layer(true, true), Some(Layer::Greeting));
    }

    #[test]
    fn submission_layer_is_selected_when_greeting_is_absent() {
        assert_eq!(modal_layer(false, true), Some(Layer::Submission));
    }

    #[test]
    fn no_modal_layer_is_selected_when_both_are_absent() {
        assert_eq!(modal_layer(false, false), None);
    }
}

/// Определяет приоритетный модальный слой без обращения к DOM.
fn modal_layer(has_selected_greeting: bool, submission_open: bool) -> Option<Layer> {
    if has_selected_greeting {
        Some(Layer::Greeting)
    } else if submission_open {
        Some(Layer::Submission)
    } else {
        None
    }
}

/// Проверяет, находится ли фокус в поле, где клавиши должны остаться нативным вводом.
fn is_interactive(element: &Element) -> bool {
    match element.tag_name().as_str() {
        "TEXTAREA" | "SELECT" => true,
        "INPUT" => {
            // Клавиатурные сочетания презентации не должны перехватывать ввод
            // в редактируемые input, но кнопки, флажки и range-слайдеры не блокируют их.
            !matches!(
                element.get_attribute("type").as_deref().unwrap_or("text"),
                "button"
                    | "checkbox"
                    | "color"
                    | "file"
                    | "hidden"
                    | "image"
                    | "radio"
                    | "range"
                    | "reset"
                    | "submit"
            )
        }
        _ => element
            .get_attribute("contenteditable")
            .is_some_and(|value| value != "false"),
    }
}

pub(crate) fn install_dialog_keyboard_handler(state: AppState) {
    let Some(document) = crate::browser::document() else {
        return;
    };
    let callback =
        Closure::<dyn FnMut(web_sys::KeyboardEvent)>::new(move |event: web_sys::KeyboardEvent| {
            // A dialog-local handler may already have consumed Escape (or another key).
            if event.default_prevented() {
                return;
            }
            let key = event.key();
            let layer = modal_layer(
                state.selected.get_cloned().is_some(),
                state.submission.open.get(),
            );

            let layer = layer.or_else(|| {
                crate::browser::document_query_selector("dialog[open]")
                    .and_then(|dialog| dialog.dyn_into::<web_sys::HtmlDialogElement>().ok())
                    .map(|dialog| dialog.id())
                    .filter(|dialog_id| dialog_id != "presentation-dialog")
                    .map(Layer::Dialog)
            });

            if let Some(layer) = layer {
                if let Some(action) = key_action(layer, &key) {
                    apply_key_action(&state, &event, action);
                }
                return;
            }

            if state.presentation.active.get() {
                let editing = event
                    .target()
                    .and_then(|target| target.dyn_into::<Element>().ok())
                    .is_some_and(|target| is_interactive(&target));
                if let Some(action) = key_action(Layer::Presentation { editing }, &key) {
                    apply_key_action(&state, &event, action);
                }
            }
        });
    if document
        .add_event_listener_with_callback("keydown", callback.as_ref().unchecked_ref())
        .is_ok()
    {
        callback.forget();
    }
}
