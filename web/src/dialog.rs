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
/// Запоминает main-узел текущего экрана как fallback для возврата фокуса.
/// Вызывается самим view через `.after_inserted`, без поиска по документу.
pub(crate) fn remember_dialog_fallback(state: &AppState, element: HtmlElement) {
    state.dialog_fallback_focus.set(Some(element));
}

/// Удаляет fallback только если удалён именно тот main-узел, который сохранён в state.
pub(crate) fn forget_dialog_fallback(state: &AppState, removed: HtmlElement) {
    let is_current = state
        .dialog_fallback_focus
        .get_cloned()
        .is_some_and(|current| current.is_same_node(Some(removed.as_ref())));
    if is_current {
        state.dialog_fallback_focus.set(None);
    }
}

/// Вызывается из Dominator `.after_removed`: DOM-узел диалога уже удалён,
/// поэтому для восстановления фокуса не нужны таймеры и ожидание кадров.
/// Фокус возвращается на сохранённый view-owned trigger; если он уже удалён
/// или отключён, используется main-узел того же экрана.
pub(crate) fn restore_dialog_focus(state: &AppState) {
    if state.active_dialog.get_cloned().is_some() {
        return;
    }
    let Some(trigger) = state.dialog_return_focus.get_cloned() else {
        return;
    };

    let trigger_available =
        crate::browser::document_contains(trigger.as_ref()) && !trigger.has_attribute("disabled");
    if trigger_available {
        let _ = trigger.focus();
    } else if let Some(fallback) = state.dialog_fallback_focus.get_cloned() {
        if crate::browser::document_contains(fallback.as_ref()) {
            let _ = fallback.focus();
        }
    }

    state.dialog_return_focus.set(None);
}

pub(crate) const SUBMISSION_DIALOG_ID: &str = "submission-dialog";

/// Закрывает активную форму и инвалидирует незавершённое чтение файла.
pub(crate) fn close_submission(state: &AppState) {
    if state.active_dialog.get_cloned() == Some(ActiveDialog::Submission) {
        state.active_dialog.set(None);
    }
    state.submission.notice.set(String::new());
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

/// Клавиатурное событие корневого view с доступом к полному DOM Event API.
pub(crate) struct AppKeyDown(web_sys::KeyboardEvent);

impl dominator::traits::StaticEvent for AppKeyDown {
    const EVENT_TYPE: &'static str = "keydown";

    fn unchecked_from_event(event: web_sys::Event) -> Self {
        Self(event.unchecked_into())
    }
}

impl AppKeyDown {
    pub(crate) fn default_prevented(&self) -> bool {
        self.0.default_prevented()
    }

    /// `None`, если пришло не настоящее `KeyboardEvent`: например, Chrome при
    /// выборе подсказки автозаполнения шлёт `keydown` как обычный `Event` без
    /// `key`, и прямой `KeyboardEvent::key()` падает в wasm-bindgen glue
    /// (`Cannot read properties of undefined (reading 'length')`).
    pub(crate) fn key(&self) -> Option<String> {
        js_sys::Reflect::get(self.0.as_ref(), &wasm_bindgen::JsValue::from_str("key"))
            .ok()
            .and_then(|value| value.as_string())
    }

    pub(crate) fn target(&self) -> Option<web_sys::EventTarget> {
        self.0.target()
    }

    pub(crate) fn prevent_default(&self) {
        self.0.prevent_default();
    }
}

/// Нативное событие `close` у `<dialog>`: в Dominator для него нет готового типа.
pub(crate) struct DialogClose;

impl dominator::traits::StaticEvent for DialogClose {
    const EVENT_TYPE: &'static str = "close";

    fn unchecked_from_event(_: web_sys::Event) -> Self {
        Self
    }
}

/// Декларативная граница Tab-последовательности: при достижении sentinel
/// фокус переводится на принадлежащий тому же view крайний контрол.
pub(crate) fn focus_sentinel(focus: impl Fn() + 'static) -> Dom {
    let focus = Rc::new(focus);
    html!("span", {
        .attr("tabindex", "0")
        .attr("aria-hidden", "true")
        .style("position", "absolute")
        .style("width", "1px")
        .style("height", "1px")
        .style("overflow", "hidden")
        .style("clip-path", "inset(50%)")
        .event(move |_: events::FocusIn| focus())
    })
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
        // showModal() owns autofocus and focus containment natively.
        let _ = dialog.show_modal();
    }
}

fn apply_key_action(state: &AppState, action: KeyAction) {
    match action {
        KeyAction::CloseGreeting => {
            state.active_dialog.set(None);
        }
        KeyAction::CloseSubmission => {
            close_submission(state);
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
    use crate::ids::{GreetingSlot, RosterSlot};
    use crate::presentation::Layer;
    use crate::state::ActiveDialog;

    #[test]
    fn active_greeting_maps_to_greeting_layer() {
        assert_eq!(
            modal_layer(Some(ActiveDialog::Greeting(GreetingSlot::Roster(
                RosterSlot::new(7)
            )))),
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

/// Обработчик привязан к корневому view через `.event`: Dominator снимает
/// listener вместе с деревом, а всплывающие события диалогов доходят до корня.
pub(crate) fn handle_dialog_keyboard(state: &AppState, event: AppKeyDown) {
    // A dialog-local handler may already have consumed Escape (or another key).
    if event.default_prevented() {
        return;
    }
    let Some(key) = event.key() else {
        return;
    };
    let active_dialog = state.active_dialog.get_cloned();
    let layer = modal_layer(active_dialog.clone());

    if let Some(layer) = layer {
        if let Some(action) = key_action(layer, &key) {
            event.prevent_default();
            apply_key_action(state, action);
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
            event.prevent_default();
            apply_key_action(state, action);
        }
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
