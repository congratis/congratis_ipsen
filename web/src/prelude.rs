//! Внешние зависимости, общие для всех модулей.

pub(crate) use congratis_api_types::{auth::User, greetings::Greeting, presence::PresenceMsg};
pub(crate) use dominator::{append_dom, clone, events, html, routing, svg, Dom};
pub(crate) use futures_signals::{
    map_ref,
    signal::{Mutable, SignalExt},
    signal_vec::{MutableVec, SignalVecExt},
};
pub(crate) use gloo_net::http::Request;
pub(crate) use serde::{Deserialize, Serialize};
pub(crate) use std::{cell::RefCell, future::Future, rc::Rc};
pub(crate) use wasm_bindgen::{closure::Closure, JsCast};
pub(crate) use wasm_bindgen_futures::{spawn_local, JsFuture};
pub(crate) use web_sys::{
    Element, EventSource, HtmlAudioElement, HtmlElement, HtmlInputElement, HtmlTextAreaElement,
    MessageEvent, NodeList, WebSocket,
};
