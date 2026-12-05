//! Диалоги: фокус-ловушка, возврат фокуса, клавиатура.

use crate::prelude::*;
use crate::presentation::{exit_presentation, key_action, KeyAction, Layer};
use crate::state::{ActiveDialog, AppState};
use futures_signals::signal::Signal;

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
        if current.active_dialog.get_cloned().is_some() {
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

/// Закрывает активную форму и инвалидирует незавершённое чтение файла.
pub(crate) fn close_submission(state: &AppState) {
    if state.active_dialog.get_cloned() == Some(ActiveDialog::Submission) {
        state.active_dialog.set(None);
    }
    state
        .submission
        .avatar_read_revision
        .set(state.submission.avatar_read_revision.get().wrapping_add(1));
    state.submission.notice.set(String::new());
    state
        .submission_notice_revision
        .set(state.submission_notice_revision.get().wrapping_add(1));
    restore_dialog_focus(state);
}

/// Активирует админский диалог по стабильному id.
pub(crate) fn open_admin_dialog(state: &AppState, id: impl Into<String>) {
    state
        .active_dialog
        .set(Some(ActiveDialog::Admin(id.into())));
}

/// Закрывает админский диалог, только если он всё ещё активен.
pub(crate) fn close_admin_dialog(state: &AppState, id: &str) {
    if state.active_dialog.get_cloned() == Some(ActiveDialog::Admin(id.to_owned())) {
        state.active_dialog.set(None);
        restore_dialog_focus(state);
    }
}

/// Сигнал условного монтирования админского диалога.
pub(crate) fn admin_dialog_signal(
    state: &AppState,
    id: impl Into<String>,
    build: impl Fn() -> Dom + 'static,
) -> impl Signal<Item = Option<Dom>> + 'static {
    let id = id.into();
    state
        .active_dialog
        .signal_cloned()
        .map(move |active| active == Some(ActiveDialog::Admin(id.clone())))
        .dedupe()
        .map(move |open| open.then(&build))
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
    // Opening is owned by the active-dialog state and mount_modal hook.
    if !dialog.open() {
        return None;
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
            state.active_dialog.set(None);
            restore_dialog_focus(state);
        }
        KeyAction::CloseSubmission => {
            close_submission(state);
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
            crate::presentation::toggle_presentation_fullscreen(state);
        }
    }
}

#[cfg(test)]
mod keyboard_layer_tests {
    use super::modal_layer;
    use crate::presentation::Layer;
    use crate::state::ActiveDialog;

    #[test]
    fn active_greeting_maps_to_greeting_layer() {
        assert_eq!(
            modal_layer(Some(ActiveDialog::Greeting(7))),
            Some(Layer::Greeting)
        );
    }

    #[test]
    fn active_submission_maps_to_submission_layer() {
        assert_eq!(
            modal_layer(Some(ActiveDialog::Submission)),
            Some(Layer::Submission)
        );
    }

    #[test]
    fn presentation_is_handled_as_its_own_keyboard_layer() {
        assert_eq!(modal_layer(None), None);
        assert_eq!(
            modal_layer(Some(ActiveDialog::Admin("admin-links-dialog".to_owned()))),
            Some(Layer::AdminDialog("admin-links-dialog".to_owned()))
        );
        assert_eq!(modal_layer(Some(ActiveDialog::Presentation)), None);
    }
}

/// Определяет активный слой исключительно по состоянию приложения.
fn modal_layer(active: Option<ActiveDialog>) -> Option<Layer> {
    match active {
        Some(ActiveDialog::Greeting(_)) => Some(Layer::Greeting),
        Some(ActiveDialog::Submission) => Some(Layer::Submission),
        Some(ActiveDialog::Admin(id)) => Some(Layer::AdminDialog(id)),
        Some(ActiveDialog::Presentation) | None => None,
    }
}

/// Проверяет, должна ли текущая цель получить клавишу для собственного поведения.
fn preserves_native_key(element: &Element, key: &str) -> bool {
    let mut current = Some(element.clone());
    while let Some(target) = current {
        let contenteditable = target.get_attribute("contenteditable");
        if preserves_native_key_for_target(
            target.tag_name().as_str(),
            target.get_attribute("type").as_deref(),
            contenteditable.as_deref(),
            key,
        ) {
            return true;
        }
        // An explicit non-editable island overrides an editable ancestor.
        if contenteditable.as_deref() == Some("false") {
            return false;
        }
        current = target.parent_element();
    }
    false
}

/// Чистая классификация клавиши без обращения к DOM.
fn preserves_native_key_for_target(
    tag_name: &str,
    input_type: Option<&str>,
    contenteditable: Option<&str>,
    key: &str,
) -> bool {
    let is_space = matches!(key, " " | "Spacebar");
    let is_arrow = matches!(key, "ArrowLeft" | "ArrowRight" | "ArrowUp" | "ArrowDown");

    match tag_name {
        "TEXTAREA" | "SELECT" => true,
        "INPUT" => match input_type.unwrap_or("text") {
            "range" => is_arrow,
            // Radio inputs use arrows to move within a group and Space to select.
            "radio" => is_arrow || is_space,
            "button" | "checkbox" | "reset" | "submit" => is_space,
            "color" | "file" | "hidden" | "image" => false,
            _ => true,
        },
        "BUTTON" | "A" => is_space,
        _ => contenteditable.is_some_and(|value| value != "false"),
    }
}

#[cfg(test)]
mod interactive_target_tests {
    use super::preserves_native_key_for_target as preserves;

    #[test]
    fn text_editors_and_select_keep_all_presentation_keys() {
        for key in ["Escape", "ArrowLeft", "ArrowRight", " ", "m", "f"] {
            assert!(preserves("INPUT", Some("text"), None, key), "{key}");
            assert!(preserves("TEXTAREA", None, None, key), "{key}");
            assert!(preserves("SELECT", None, None, key), "{key}");
            assert!(preserves("DIV", None, Some("true"), key), "{key}");
            assert!(preserves("DIV", None, Some("plaintext-only"), key), "{key}");
        }
        assert!(preserves("INPUT", None, None, "Escape"));
        assert!(preserves("DIV", None, Some(""), "Escape"));
        assert!(!preserves("DIV", None, Some("false"), "Escape"));
    }

    #[test]
    fn range_and_radio_keep_their_native_keyboard_keys() {
        for key in ["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"] {
            assert!(preserves("INPUT", Some("range"), None, key), "{key}");
            assert!(preserves("INPUT", Some("radio"), None, key), "{key}");
        }
        assert!(preserves("INPUT", Some("radio"), None, " "));
        for key in ["Escape", " ", "m", "f"] {
            assert!(!preserves("INPUT", Some("range"), None, key), "{key}");
        }
        for key in ["Escape", "m", "f"] {
            assert!(!preserves("INPUT", Some("radio"), None, key), "{key}");
        }
    }

    #[test]
    fn buttons_links_and_checkboxes_keep_space_for_native_activation() {
        for key in [" ", "Spacebar"] {
            assert!(preserves("BUTTON", None, None, key), "button {key}");
            assert!(preserves("A", None, None, key), "link {key}");
            assert!(
                preserves("INPUT", Some("button"), None, key),
                "input button {key}"
            );
            assert!(
                preserves("INPUT", Some("checkbox"), None, key),
                "checkbox {key}"
            );
            assert!(
                preserves("INPUT", Some("submit"), None, key),
                "submit {key}"
            );
        }
        assert!(!preserves("BUTTON", None, None, "ArrowRight"));
        assert!(!preserves("A", None, None, "ArrowLeft"));
        assert!(!preserves("SUMMARY", None, None, " "));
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
            let active_dialog = state.active_dialog.get_cloned();
            let layer = modal_layer(active_dialog.clone());

            if let Some(layer) = layer {
                if let Some(action) = key_action(layer, &key) {
                    apply_key_action(&state, &event, action);
                }
                return;
            }

            if active_dialog == Some(ActiveDialog::Presentation) {
                let preserves_native_key = event
                    .target()
                    .and_then(|target| target.dyn_into::<Element>().ok())
                    .is_some_and(|target| preserves_native_key(&target, &key));
                if let Some(action) = key_action(
                    Layer::Presentation {
                        preserves_native_key,
                    },
                    &key,
                ) {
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
