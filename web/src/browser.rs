//! Мелкие браузерные операции: буфер обмена и скачивание текстового файла.

use crate::prelude::*;
use dominator::events::Input;
use futures_signals::signal::{Signal, SignalExt};
use js_sys::{Array, Function, Promise, Reflect};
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

/// Извлекает состояние checkbox из события change.\npub(crate) fn checked(event: &dominator::events::Change) -> Option<bool> {\n    event\n        .target()?\n        .dyn_ref::<HtmlInputElement>()\n        .map(HtmlInputElement::checked)\n}\n\n/// Привязывает текстовый signal к input/textarea без повторения event-target boilerplate.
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
    let clicked = document
        .create_element("a")
        .ok()
        .and_then(|element| element.dyn_into::<HtmlElement>().ok())
        .map(|anchor| {
            let _ = anchor.set_attribute("href", &url);
            let _ = anchor.set_attribute("download", filename);
            anchor.click();
        })
        .is_some();
    let _ = Url::revoke_object_url(&url);
    clicked
}
