//! Стили приложения, вшитые в код (без `style.css` и без именованных CSS-классов).

mod engine;
mod global;
mod parts;

pub(crate) use global::install;
pub(crate) use parts::*;
