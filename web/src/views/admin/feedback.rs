//! Единые пустые состояния и уведомления админки.

use crate::prelude::*;
use crate::styles;

pub(crate) fn empty_state(title: &'static str, description: &'static str) -> Dom {
    html!("section", {
        .class(styles::adm_empty_state())
        .child(html!("strong", {.text(title)}))
        .child(html!("p", {.text(description)}))
    })
}
