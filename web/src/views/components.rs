//! Переиспользуемые UI-компоненты.

use crate::dialog::{mount_modal, DialogClose};
use crate::draft::persist_draft;
use crate::prelude::*;
use crate::realtime::presence::send_presence_activity;
use crate::state::{AppState, EndReason};
use crate::styles;
use futures_signals::signal::Signal;

/// Визуальное оформление общей группы выбора.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ChoiceLook {
    Underline,
    Chip,
}

impl ChoiceLook {
    fn group_class(self) -> String {
        match self {
            Self::Underline => styles::adm_tabs(),
            Self::Chip => styles::adm_filters(),
        }
    }

    fn button_class(self) -> String {
        match self {
            Self::Underline => styles::adm_tab(),
            Self::Chip => styles::adm_chip(),
        }
    }

    fn active_class(self) -> String {
        match self {
            Self::Underline => styles::adm_tab_active(),
            Self::Chip => styles::adm_chip_active(),
        }
    }
}

/// Семантика группы выбора не зависит от её визуального оформления.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ChoiceSemantics {
    Tab { panel_id: &'static str },
    Toggle,
}

/// Возвращает индекс следующей вкладки для клавиш навигации.
pub(crate) fn next_tab(key: &str, current: usize, len: usize) -> Option<usize> {
    if len == 0 || current >= len {
        return None;
    }
    match key {
        "ArrowRight" => Some((current + 1) % len),
        "ArrowLeft" => Some((current + len - 1) % len),
        "Home" => Some(0),
        "End" => Some(len - 1),
        _ => None,
    }
}

/// Стабильный id кнопки группы выбора; используется и для возврата фокуса.
pub(crate) fn choice_option_id(label: &str, index: usize) -> String {
    format!("choice-{}-{index}", label.replace(' ', "-"))
}

/// Типизированная группа выбора с единым состоянием и ARIA-семантикой.
pub(crate) fn choice_group<T: Copy + PartialEq + 'static>(
    label: &'static str,
    options: &'static [(T, &'static str)],
    selected: &Mutable<T>,
    look: ChoiceLook,
    semantics: ChoiceSemantics,
) -> Dom {
    choice_group_with_label(label, options, selected, look, semantics, |_, text| {
        text.to_owned()
    })
}

/// Вариант группы выбора с динамической подписью (например, счётчиками фильтров).
pub(crate) fn choice_group_with_label<T: Copy + PartialEq + 'static>(
    label: &'static str,
    options: &'static [(T, &'static str)],
    selected: &Mutable<T>,
    look: ChoiceLook,
    semantics: ChoiceSemantics,
    display: impl Fn(T, &'static str) -> String,
) -> Dom {
    let group_class = look.group_class();
    let button_class = look.button_class();
    let active_class = look.active_class();
    let is_tab = matches!(semantics, ChoiceSemantics::Tab { .. });
    let focus_request = Mutable::new((None::<usize>, 0u32));

    html!("div", {
        .class(group_class)
        .attr("role", if is_tab { "tablist" } else { "group" })
        .attr("aria-label", label)
        .children(options.iter().enumerate().map(|(index, (value, text))| {
            let value = *value;
            let button_id = choice_option_id(label, index);
            let button_class = button_class.clone();
            let active_class = active_class.clone();
            let display_text = display(value, text);
            let is_sel = || selected.signal().map(move |current| current == value);

            html!("button", {
                .class(button_class)
                .class_signal(active_class, is_sel())
                .attr("type", "button")
                .attr("id", &button_id)
                .focused_signal(focus_request.signal().map(move |(target, _)| target == Some(index)))
                .apply_if(is_tab, |builder| {
                    let ChoiceSemantics::Tab { panel_id } = semantics else { unreachable!() };
                    builder
                        .attr("role", "tab")
                        .attr("aria-controls", panel_id)
                        .attr_signal("aria-selected", crate::browser::aria_bool(is_sel()))
                        .attr_signal("tabindex", selected.signal().map(move |current| {
                            if current == value { "0" } else { "-1" }
                        }))
                })
                .apply_if(!is_tab, |builder| {
                    builder.attr_signal("aria-pressed", crate::browser::aria_bool(is_sel()))
                })
                .text(&display_text)
                .event(clone!(selected => move |_: events::Click| selected.set(value)))
                .event(clone!(selected, focus_request => move |event: crate::dialog::AppKeyDown| {
                    if !is_tab || options.is_empty() {
                        return;
                    }
                    let Some(key) = event.key() else {
                        return;
                    };
                    let current = selected.get();
                    let current_index = options
                        .iter()
                        .position(|(candidate, _)| *candidate == current)
                        .unwrap_or(index);
                    let Some(next_index) = next_tab(key.as_str(), current_index, options.len()) else {
                        return;
                    };
                    event.prevent_default();
                    selected.set(options[next_index].0);
                    let (_, revision) = focus_request.get_cloned();
                    focus_request.set((Some(next_index), revision.wrapping_add(1)));
                }))
            })
        }))
    })
}

/// Общая оболочка таблицы админки; сохраняет единые классы и доступное имя.
pub(crate) fn table_shell(label: &'static str, head: Dom, body: Dom) -> Dom {
    html!("div", {
        .class(styles::adm_table_wrap())
        .child(html!("table", {
            .class(styles::adm_table())
            .attr("aria-label", label)
            .child(head)
            .child(body)
        }))
    })
}

/// Заголовочная ячейка таблицы с едиными семантическими атрибутами.
pub(crate) fn th(label: &'static str) -> Dom {
    html!("th", {
        .class(styles::adm_th())
        .attr("scope", "col")
        .text(label)
    })
}

/// Заголовочная ячейка для действий: доступна скринридеру, но визуально скрыта.
pub(crate) fn th_sr_only(label: &'static str) -> Dom {
    html!("th", {
        .class(styles::adm_th())
        .attr("scope", "col")
        .child(html!("span", {
            .class(styles::adm_sr_only())
            .text(label)
        }))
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
    field_with_disabled(
        label,
        placeholder,
        value,
        is_textarea,
        draft_state,
        draft_subject_id,
        futures_signals::signal::always(false),
    )
}

/// Form field whose editability follows the current session lifecycle.
pub(crate) fn field_with_disabled<S: Signal<Item = bool> + 'static>(
    label: &'static str,
    placeholder: &'static str,
    value: Mutable<String>,
    is_textarea: bool,
    draft_state: Option<AppState>,
    draft_subject_id: Option<String>,
    disabled: S,
) -> Dom {
    if is_textarea {
        html!("label", { .class(styles::form_field_label()).text(label).child(html!("textarea", {
            .class(styles::form_field_input())
            .attr("rows", "4").attr("maxlength", "500").attr("placeholder", placeholder)
            .prop_signal("disabled", disabled)
            .prop_signal("value", value.signal_cloned())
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
            .prop_signal("disabled", disabled)
            .prop_signal("value", value.signal_cloned())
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

/// Persistent recovery prompt driven by the session lifecycle.
pub(crate) fn session_ended_notice(state: &AppState) -> impl Signal<Item = Option<Dom>> {
    // Без сессии напоминать не о чем: уведомление не показывается.
    let ended = state
        .current_session()
        .map(|session| session.ended.clone())
        .unwrap_or_else(|| Mutable::new(None))
        .signal();
    let state = state.clone();
    ended.map(move |reason| {
        reason.map(|reason| {
            let message = match reason {
                EndReason::Expired => {
                    "Срок действия сессии истёк. Войдите заново, чтобы продолжить."
                }
                EndReason::Replaced => {
                    "Вы вошли с другого устройства. Войдите заново, чтобы продолжить."
                }
            };
            html!("section", {
                .class(styles::note())
                .attr("role", "alert")
                .attr("data-testid", "session-ended-notice")
                .style("display", "flex")
                .style("align-items", "center")
                .style("justify-content", "space-between")
                .style("gap", "12px")
                .child(html!("span", {.text(message)}))
                .child(html!("button", {
                    .class(styles::secondary())
                    .attr("type", "button")
                    .attr("data-testid", "session-relogin")
                    .text("Войти заново")
                    .event(clone!(state => move |_: events::Click| {
                        crate::session::restart_login(state.clone());
                    }))
                }))
            })
        })
    })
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
    avatar_dom_styled(surname, first_name, avatar_url, styles::avatar)
}

/// Аватар внутри строки (карточка ленты, ячейка таблицы): прижат к левому краю, а не центрируется.
pub(crate) fn avatar_row_dom(surname: &str, first_name: &str, avatar_url: Option<String>) -> Dom {
    avatar_dom_styled(surname, first_name, avatar_url, styles::row_avatar)
}

fn avatar_dom_styled(
    surname: &str,
    first_name: &str,
    avatar_url: Option<String>,
    class: fn(bool) -> String,
) -> Dom {
    if let Some(url) = avatar_url {
        html!("img", { .class(class(false)).attr("data-testid", "participant-avatar").attr("src", &url).attr("alt", &format!("{surname} {first_name}")).attr("loading", "eager").attr("decoding", "async") })
    } else {
        let initials = format!(
            "{}{}",
            surname.chars().next().unwrap_or('?'),
            first_name.chars().next().unwrap_or('?')
        )
        .to_uppercase();
        html!("div", { .class(class(true)).attr("aria-label", &format!("{surname} {first_name}")).text(&initials) })
    }
}

/// Параметры общего контейнера модального окна админки.
pub(crate) struct ModalCfg<'a> {
    pub(crate) id: &'a str,
    pub(crate) title_id: &'a str,
    pub(crate) close_label: Option<&'static str>,
    pub(crate) on_close: Option<Box<dyn Fn()>>,
    pub(crate) on_removed: Option<Box<dyn Fn()>>,
    pub(crate) block_escape: bool,
}

/// Общая оболочка диалога. Содержимое и его DOM остаются ответственностью вызывающего view.
pub(crate) fn modal(cfg: ModalCfg<'_>, body: impl FnOnce(Option<Dom>) -> Dom) -> Dom {
    let on_close: Option<Rc<dyn Fn()>> = cfg.on_close.map(Rc::from);
    let on_removed: Option<Rc<dyn Fn()>> = cfg.on_removed.map(Rc::from);
    let button_close = on_close.clone();
    let close_button = cfg.close_label.map(|label| {
        html!("button", {
            .class(styles::close())
            .attr("type", "button")
            .attr("aria-label", label)
            .text("×")
            .apply_if(button_close.is_some(), |button| {
                let on_close = button_close.clone();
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
        .attr("id", cfg.id)
        .after_inserted(mount_modal)
        .after_removed(move |_| {
            if let Some(handler) = &on_removed {
                handler();
            }
        })
        .event(move |_: DialogClose| {
            if let Some(handler) = &on_close {
                handler();
            }
        })
        .attr("aria-modal", "true")
        .attr("aria-labelledby", cfg.title_id)
        .apply_if(cfg.block_escape, |builder| {
            builder.event(|event: crate::dialog::AppKeyDown| {
                if event.key().as_deref() == Some("Escape") {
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
            .prop_signal("value", value.signal_cloned())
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

#[cfg(test)]
mod tests {
    use super::next_tab;

    #[test]
    fn next_tab_wraps_and_handles_home_end() {
        assert_eq!(next_tab("ArrowRight", 2, 3), Some(0));
        assert_eq!(next_tab("ArrowLeft", 0, 3), Some(2));
        assert_eq!(next_tab("Home", 2, 3), Some(0));
        assert_eq!(next_tab("End", 0, 3), Some(2));
        assert_eq!(next_tab("Enter", 1, 3), None);
        assert_eq!(next_tab("ArrowRight", 0, 0), None);
        assert_eq!(next_tab("ArrowRight", 3, 3), None);
    }
}
