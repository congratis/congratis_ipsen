//! Переиспользуемые UI-компоненты.

use crate::draft::persist_draft;
use crate::prelude::*;
use crate::realtime::presence::send_presence_activity;
use crate::state::AppState;
use crate::styles;
use futures_signals::signal::Signal;


/// Отображает удалённый список в трёх состояниях: загрузка, пустой список и данные.
pub(crate) fn remote_list<T: 'static>(
    source: impl Signal<Item = Option<Vec<T>>> + 'static,
    loading: &'static str,
    empty: impl Fn() -> Dom + 'static,
    ready: impl Fn(Vec<T>) -> Dom + 'static,
) -> impl Signal<Item = Option<Dom>> {
    source.map(move |data| {
        Some(match data {
            None => html!("p", {
                .class(styles::muted())
                .text(loading)
            }),
            Some(items) if items.is_empty() => empty(),
            Some(items) => ready(items),
        })
    })
}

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

/// Параметры общего контейнера модального окна админки.
pub(crate) struct ModalCfg {
    pub(crate) id: String,
    pub(crate) title_id: String,
    pub(crate) close_label: Option<&'static str>,
    pub(crate) on_close: Option<Box<dyn Fn()>>,
    pub(crate) block_escape: bool,
}

/// Общая оболочка диалога. Содержимое и его DOM остаются ответственностью вызывающего view.
pub(crate) fn modal(cfg: ModalCfg, body: impl FnOnce(Option<Dom>) -> Dom) -> Dom {
    let on_close = cfg.on_close;
    let close_button = cfg.close_label.map(|label| {
        html!("button", {
            .class(styles::close())
            .attr("type", "button")
            .attr("aria-label", label)
            .text("×")
            .apply_if(on_close.is_some(), |button| {
                button.event(move |_: events::Click| {
                    if let Some(handler) = &on_close {
                        handler();
                    }
                })
            })
        })
    });
    html!("dialog", {
        .class(styles::overlay())
        .attr("id", &cfg.id)
        .attr("aria-modal", "true")
        .attr("aria-labelledby", &cfg.title_id)
        .apply_if(cfg.block_escape, |builder| {
            builder.event(|event: events::KeyDown| {
                if event.key() == "Escape" {
                    event.prevent_default();
                }
            })
        })
        .child(body(close_button))
    })
}

/// Атрибуты текстового поля админской формы.
pub(crate) struct FieldAttrs {
    pub(crate) input_type: &'static str,
    pub(crate) max_length: Option<&'static str>,
    pub(crate) autocomplete: Option<&'static str>,
}

/// Поле админской формы с постоянной ARIA-областью ошибки.
pub(crate) fn admin_field(
    label: &'static str,
    id: &str,
    value: &Mutable<String>,
    error: &Mutable<Option<String>>,
    attrs: FieldAttrs,
) -> Dom {
    let error_id = format!("{id}-error");
    html!("label", {
        .class(styles::adm_list_label())
        .text(label)
        .child(html!("input", {
            .class(styles::adm_list_input())
            .attr("id", id)
            .attr("type", attrs.input_type)
            .attr("aria-describedby", &error_id)
            .attr_signal("aria-invalid", error.signal_cloned().map(|message| {
                if message.is_some() { "true" } else { "false" }
            }))
            .apply_if(attrs.max_length.is_some(), |builder| {
                builder.attr("maxlength", attrs.max_length.unwrap_or_default())
            })
            .apply_if(attrs.autocomplete.is_some(), |builder| {
                builder.attr("autocomplete", attrs.autocomplete.unwrap_or_default())
            })
            .prop("value", &value.get_cloned())
            .event(clone!(value, error => move |event: events::Input| {
                if let Some(next) = crate::browser::input_value(&event) {
                    value.set(next);
                    error.set(None);
                }
            }))
        }))
        .child(html!("span", {
            .class(styles::adm_notice())
            .style("display", "block")
            .attr("id", &error_id)
            .attr("role", "alert")
            .text_signal(error.signal_cloned().map(|message| message.unwrap_or_default()))
        }))
    })
}
