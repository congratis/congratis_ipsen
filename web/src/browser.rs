//! Мелкие браузерные операции: буфер обмена и скачивание текстового файла.

use crate::prelude::*;
use dominator::events::Input;
use futures_signals::signal::{Signal, SignalExt};
use js_sys::{Array, Function, Promise, Reflect};
use std::cell::Cell;
use wasm_bindgen::JsValue;
use web_sys::{Blob, Url, Window};

/// Возвращает окно браузера, если код выполняется в DOM-контексте.
pub(crate) fn win() -> Option<Window> {
    web_sys::window()
}

/// Возвращает документ браузера, если DOM-контекст доступен.
pub(crate) fn document() -> Option<web_sys::Document> {
    win().and_then(|window| window.document())
}

/// Получает DOM-элемент по id и преобразует его к требуемому типу.
pub(crate) fn element_by_id<T: JsCast>(id: &str) -> Option<T> {
    document()?.get_element_by_id(id)?.dyn_into().ok()
}

/// Выполняет CSS-поиск в документе и возвращает найденный элемент.
pub(crate) fn document_query_selector(selector: &str) -> Option<web_sys::Element> {
    document()?.query_selector(selector).ok().flatten()
}

/// Выполняет CSS-поиск внутри конкретного DOM-элемента.
pub(crate) fn element_query_selector(
    root: &web_sys::Element,
    selector: &str,
) -> Option<web_sys::Element> {
    root.query_selector(selector).ok().flatten()
}

/// Возвращает список элементов, найденных внутри DOM-элемента.
pub(crate) fn element_query_selector_all(
    root: &web_sys::Element,
    selector: &str,
) -> Option<web_sys::NodeList> {
    root.query_selector_all(selector).ok()
}

/// Возвращает текущий DOM-элемент в фокусе.
pub(crate) fn active_element() -> Option<web_sys::Element> {
    document()?.active_element()
}

/// Проверяет, принадлежит ли узел текущему документу.
pub(crate) fn document_contains(node: &web_sys::Node) -> bool {
    document().is_some_and(|document| document.contains(Some(node)))
}

/// Ищет ближайшего предка, соответствующего CSS-селектору.
pub(crate) fn closest_element(
    element: &web_sys::Element,
    selector: &str,
) -> Option<web_sys::Element> {
    element.closest(selector).ok().flatten()
}

/// Проверяет, содержит ли DOM-элемент указанный узел.
pub(crate) fn element_contains(root: &web_sys::Element, node: &web_sys::Node) -> bool {
    root.contains(Some(node))
}

/// Переводит фокус на элемент с указанным id, если он существует.
pub(crate) fn focus_id(id: &str) {
    if let Some(element) = element_by_id::<web_sys::HtmlElement>(id) {
        let _ = element.focus();
    }
}

/// Идентификатор браузерного таймера с безопасной очисткой предыдущего значения.
#[derive(Default)]
pub(crate) struct TimeoutHandle {
    id: Cell<Option<i32>>,
}

impl TimeoutHandle {
    pub(crate) fn clear(&self) {
        if let Some(id) = self.id.replace(None) {
            if let Some(window) = win() {
                window.clear_timeout_with_handle(id);
            }
        }
    }

    pub(crate) fn set(&self, id: i32) {
        self.clear();
        self.id.set(Some(id));
    }
}

impl Drop for TimeoutHandle {
    fn drop(&mut self) {
        self.clear();
    }
}

/// Планирует одноразовый callback браузерного таймера.
pub(crate) fn set_timeout(callback: &JsValue, delay_ms: i32) -> Option<i32> {
    win()?
        .set_timeout_with_callback_and_timeout_and_arguments_0(
            callback.unchecked_ref(),
            delay_ms,
        )
        .ok()
}

/// Выполняет `f` через `n` кадров анимации.
pub(crate) fn after_frames(n: u32, f: impl FnOnce() + 'static) {
    fn go(n: u32, f: Box<dyn FnOnce()>) {
        let Some(window) = win() else {
            return;
        };
        let callback = Closure::once_into_js(move || {
            if n <= 1 {
                f();
            } else {
                go(n - 1, f);
            }
        });
        let _ = window.request_animation_frame(callback.unchecked_ref());
    }

    go(n, Box::new(f));
}

/// Преобразует boolean-сигнал в строковое значение HTML-атрибута.
pub(crate) fn aria_bool<S>(signal: S) -> impl Signal<Item = &'static str>
where
    S: Signal<Item = bool> + 'static,
{
    signal.map(|value| if value { "true" } else { "false" })
}

/// Извлекает значение из события input или textarea.
pub(crate) fn input_value(event: &Input) -> Option<String> {
    let target = event.target()?;
    target
        .dyn_ref::<HtmlInputElement>()
        .map(HtmlInputElement::value)
        .or_else(|| {
            target
                .dyn_ref::<HtmlTextAreaElement>()
                .map(HtmlTextAreaElement::value)
        })
}

/// Извлекает состояние checkbox из события change.
pub(crate) fn checked(event: &dominator::events::Change) -> Option<bool> {
    event
        .target()?
        .dyn_ref::<HtmlInputElement>()
        .map(HtmlInputElement::checked)
}

/// Привязывает текстовый signal к input/textarea без повторения event-target boilerplate.
pub(crate) fn bind(value: &Mutable<String>) -> impl FnMut(Input) + 'static {
    let value = value.clone();
    move |event| {
        if let Some(next) = input_value(&event) {
            value.set(next);
        }
    }
}

/// Возвращает origin текущей страницы или пустую строку вне браузера.
pub(crate) fn window_origin() -> String {
    win()
        .map(|window| window.location().origin().unwrap_or_default())
        .unwrap_or_default()
}

/// Собирает персональную ссылку-приглашение.
pub(crate) fn invite_url(token: &str) -> String {
    format!("{}/#invite={token}", window_origin())
}

/// Показывает нативное подтверждение браузера.
pub(crate) fn confirm(message: &str) -> bool {
    win()
        .and_then(|window| window.confirm_with_message(message).ok())
        .unwrap_or(false)
}

/// Копирует текст через `navigator.clipboard.writeText`. `false`, если API недоступен
/// (небезопасный контекст, запрет браузера). Через `Reflect`, чтобы не зависеть от
/// версии сигнатур `web_sys::Clipboard`.
pub(crate) async fn copy_text(text: &str) -> bool {
    let Some(window) = web_sys::window() else {
        return false;
    };
    let clipboard = Reflect::get(&window, &JsValue::from_str("navigator"))
        .and_then(|navigator| Reflect::get(&navigator, &JsValue::from_str("clipboard")));
    let Ok(clipboard) = clipboard else {
        return false;
    };
    if clipboard.is_undefined() || clipboard.is_null() {
        return false;
    }
    let Some(write) = Reflect::get(&clipboard, &JsValue::from_str("writeText"))
        .ok()
        .and_then(|value| value.dyn_into::<Function>().ok())
    else {
        return false;
    };
    let Some(promise) = write
        .call1(&clipboard, &JsValue::from_str(text))
        .ok()
        .and_then(|value| value.dyn_into::<Promise>().ok())
    else {
        return false;
    };
    JsFuture::from(promise).await.is_ok()
}

/// Предлагает браузеру скачать `content` как файл `filename` (через `Blob` и `<a download>`).
pub(crate) fn download_text(filename: &str, content: &str) -> bool {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return false;
    };
    let parts = Array::new();
    parts.push(&JsValue::from_str(content));
    let Ok(blob) = Blob::new_with_str_sequence(&parts) else {
        return false;
    };
    let Ok(url) = Url::create_object_url_with_blob(&blob) else {
        return false;
    };
    let Some(anchor) = document
        .create_element("a")
        .ok()
        .and_then(|element| element.dyn_into::<HtmlElement>().ok())
    else {
        let _ = Url::revoke_object_url(&url);
        return false;
    };
    let _ = anchor.set_attribute("href", &url);
    let _ = anchor.set_attribute("download", filename);
    anchor.click();
    let _ = Url::revoke_object_url(&url);
    true
}
