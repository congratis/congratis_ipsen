//! Переиспользуемые UI-компоненты.

use crate::draft::persist_draft;
use crate::prelude::*;
use crate::realtime::presence::send_presence_activity;
use crate::state::AppState;
use crate::styles;

pub(crate) fn field(
    label: &'static str,
    placeholder: &'static str,
    value: Mutable<String>,
    is_textarea: bool,
    draft_state: Option<AppState>,
    draft_subject_id: Option<String>,
) -> Dom {
    if is_textarea {
        html!("label", { .class(styles::form_field_label()).text(label).child(html!("textarea", {
            .class(styles::form_field_input())
            .attr("rows", "4").attr("maxlength", "500").attr("placeholder", placeholder)
            .prop("value", &value.get_cloned())
            .event(clone!(value, draft_state, draft_subject_id => move |event: events::Input| {
                if let Some(target) = event.target() {
                    if let Ok(input) = target.dyn_into::<HtmlTextAreaElement>() {
                        value.set(input.value());
                        if let Some(state) = &draft_state { send_presence_activity(state); }
                        if let (Some(state), Some(subject_id)) = (&draft_state, &draft_subject_id) {
                            persist_draft(state, subject_id);
                        }
                    }
                }
            }))
        })) })
    } else {
        html!("label", { .class(styles::form_field_label()).text(label).child(html!("input", {
            .class(styles::form_field_input())
            .attr("type", "text").attr("maxlength", "80").attr("placeholder", placeholder)
            .prop("value", &value.get_cloned())
            .event(clone!(value, draft_state, draft_subject_id => move |event: events::Input| {
                if let Some(target) = event.target() {
                    if let Ok(input) = target.dyn_into::<HtmlInputElement>() {
                        value.set(input.value());
                        if let Some(state) = &draft_state { send_presence_activity(state); }
                        if let (Some(state), Some(subject_id)) = (&draft_state, &draft_subject_id) {
                            persist_draft(state, subject_id);
                        }
                    }
                }
            }))
        })) })
    }
}
pub(crate) fn ipsen_brand() -> Dom {
    html!("a", {
        .class(styles::ipsen_brand())
        .attr("href", "https://www.ipsen.com/")
        .attr("target", "_blank")
        .attr("rel", "noopener noreferrer")
        .attr("aria-label", "Ipsen — официальный сайт")
        .child(html!("img", {
            .class(styles::ipsen_brand_img())
            .attr("src", "https://www.ipsen.com/wp-content/uploads/2023/12/Latest_Ipsen-logo_168x48.svg")
            .attr("alt", "Ipsen")
            .attr("width", "168")
            .attr("height", "48")
        }))
    })
}

pub(crate) fn avatar_dom(surname: &str, first_name: &str, avatar_url: Option<String>) -> Dom {
    if let Some(url) = avatar_url {
        html!("img", { .class(styles::avatar(false)).attr("data-testid", "participant-avatar").attr("src", &url).attr("alt", &format!("{surname} {first_name}")).attr("loading", "eager").attr("decoding", "async") })
    } else {
        let initials = format!(
            "{}{}",
            surname.chars().next().unwrap_or('?'),
            first_name.chars().next().unwrap_or('?')
        )
        .to_uppercase();
        html!("div", { .class(styles::avatar(true)).attr("aria-label", &format!("{surname} {first_name}")).text(&initials) })
    }
}

/// Кнопка «назад/вперёд». `None` вместо обработчика даёт неактивную кнопку.
pub(crate) fn nav_button(
    class: String,
    label: &'static str,
    aria: &'static str,
    autofocus: bool,
    on_click: Option<Box<dyn Fn()>>,
) -> Dom {
    let enabled = on_click.is_some();
    html!("button", {
        .class(class)
        .attr("type", "button")
        .attr("aria-label", aria)
        .text(label)
        .apply_if(autofocus, |b| b.attr("autofocus", ""))
        .apply_if(!enabled, |b| b.attr("disabled", ""))
        .apply_if(enabled, |b| b.event(move |_: events::Click| {
            if let Some(handler) = &on_click {
                handler();
            }
        }))
    })
}
