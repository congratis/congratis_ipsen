//! Лендинг и экран загрузки.

use crate::app::leave_invitation;
use crate::browser::bind;
use crate::prelude::*;
use crate::route::{parse_invitation_input, INVITATION_TIMEOUT_MS};
use crate::state::AppState;
use crate::styles;
use crate::views::components::button_spinner;
use crate::views::ornaments::ornament_positions_in_image;

fn guest_ornaments(count: usize) -> Dom {
    let points = ornament_positions_in_image(count);
    html!("div", {
        .class(styles::guest_hotspots())
        .attr("aria-hidden", "true")
        .children(points.iter().enumerate().map(|(index, (x, y))| {
            let mine = index == 0;
            html!("span", {
                .class(styles::guest_ornament(mine))
                .style("left", &format!("{x}%"))
                .style("top", &format!("{y}%"))
                .text(if mine { "вы" } else { "" })
            })
        }))
    })
}

pub(crate) fn loading_screen() -> Dom {
    html!("main", {
        .class(styles::shell(false))
        .attr("aria-busy", "true")
        .child(html!("h1", {.text("Загрузка…")}))
    })
}

/// Кнопка обмена приглашения: пока идёт запрос, она заблокирована и показывает спиннер.
fn exchange_button(
    state: &AppState,
    label: &'static str,
    test_id: &'static str,
    on_click: impl FnMut(events::Click) + 'static,
) -> Dom {
    let pending = state
        .auth
        .signal_ref(|auth| auth.is_exchanging())
        .dedupe()
        .broadcast();
    html!("button", {
        .class(styles::primary_block(4))
        .style("position", "relative")
        .attr("type", "button")
        .attr("data-testid", test_id)
        .attr_signal("aria-busy", crate::browser::aria_bool(pending.signal()))
        .prop_signal("disabled", pending.signal())
        .child(html!("span", {
            // Прозрачность, а не удаление: размер и доступное имя кнопки сохраняются.
            .style_signal("opacity", pending.signal().map(|pending| if pending { "0" } else { "1" }))
            .text(label)
        }))
        .child(button_spinner(pending.signal()))
        .event(on_click)
    })
}

/// Экран подтверждения приглашения: просмотр ссылки не активирует одноразовый токен.
pub(crate) fn invitation_screen(state: AppState, token: String) -> Dom {
    html!("main", {
        .class(styles::shell(false))
        .child(html!("div", {.class(styles::eyebrow()).text("A LITTLE CHRISTMAS MAGIC")}))
        .child(html!("h1", {
            .text("Ёлка добрых ")
            .child(html!("span", {.text("пожеланий")}))
        }))
        .child(html!("section", {
            .class(styles::guest_scene())
            .attr("aria-label", "Ёлка с закрытыми поздравлениями")
            .attr("data-testid", "guest-scene")
            .child(html!("div", {
                .class(styles::guest_scene_world())
                .child(html!("img", {
                    .class(styles::guest_scene_art())
                    .attr("src", "/christmas-tree.webp")
                    .attr("alt", "Новогодняя ёлка, доступная по персональному приглашению")
                }))
                .child_signal(state.campaign_count.signal().map(|count| Some(guest_ornaments(count))))
            }))
            .child(html!("div", {
                .class(styles::guest_lock())
                .attr("aria-hidden", "true")
                .text("🔒")
            }))
        }))
        .child(html!("section", {
            .class(styles::guest_invitation_panel())
            .child(html!("h2", {
                .class(styles::guest_invitation_title())
                .text("Твоё приглашение готово")
            }))
            .child(html!("p", {
                .class(styles::guest_invitation_description())
                .text("Нажми кнопку, чтобы активировать личное приглашение и войти на ёлку команды.")
            }))
            .child(exchange_button(
                &state,
                "Войти на ёлку",
                "activate-invitation",
                clone!(state, token => move |_: events::Click| {
                    crate::session::begin_invitation(state.clone(), token.clone());
                }),
            ))
            .child(html!("p", {
                .class(styles::guest_invitation_description())
                .text(&format!(
                    "Если не продолжить, через {} секунд вернём тебя на главную страницу.",
                    INVITATION_TIMEOUT_MS / 1000
                ))
            }))
            .child(html!("button", {
                .class(styles::secondary())
                .attr("type", "button")
                .attr("data-testid", "cancel-invitation")
                .prop_signal("disabled", state.auth.signal_cloned().map(|auth| auth.is_exchanging()))
                .text("Отмена")
                .event(|_: events::Click| leave_invitation())
            }))
        }))
        .child(html!("div", {
            .class(styles::note())
            .text_signal(state.note.signal_cloned())
        }))
    })
}

pub(crate) fn landing_screen(state: AppState) -> Dom {
    html!("main", {
        .class(styles::shell(false))
        .child(html!("div", {.class(styles::eyebrow()).text("A LITTLE CHRISTMAS MAGIC")}))
        .child(html!("h1", {
            .text("Ёлка добрых ")
            .child(html!("span", {.text("пожеланий")}))
        }))
        .child(html!("section", {
            .class(styles::guest_scene())
            .attr("aria-label", "Ёлка с закрытыми поздравлениями")
            .attr("data-testid", "guest-scene")
            .child(html!("div", {
                .class(styles::guest_scene_world())
                .child(html!("img", {
                    .class(styles::guest_scene_art())
                    .attr("src", "/christmas-tree.webp")
                    .attr("alt", "Новогодняя ёлка, доступная по персональному приглашению")
                }))
                .child_signal(state.campaign_count.signal().map(|count| Some(guest_ornaments(count))))
            }))
            .child(html!("div", {
                .class(styles::guest_lock())
                .attr("aria-hidden", "true")
                .text("🔒")
            }))
        }))
        .child(html!("section", {
            .class(styles::guest_invitation_panel())
            .child(html!("h2", {
                .class(styles::guest_invitation_title())
                .text("У тебя есть приглашение?")
            }))
            .child(html!("p", {
                .class(styles::guest_invitation_description())
                .text("Вставь персональную ссылку или код приглашения, чтобы открыть ёлку команды. Ссылка личная, не пересылайте.")
            }))
            .child(html!("label", {
                .class(styles::guest_invitation_label())
                .text("Ссылка или код приглашения")
                .child(html!("input", {
                    .attr("type", "text")
                    .attr("autocomplete", "off")
                    .attr("placeholder", "Вставь ссылку или 64-значный код")
                    .attr("aria-label", "Ссылка или код приглашения")
                    .prop_signal("value", state.invitation_input.signal_cloned())
                    .event(bind(&state.invitation_input))
                }))
            }))
            .child(exchange_button(
                &state,
                "Открыть приглашение",
                "open-invitation",
                clone!(state => move |_: events::Click| {
                    match parse_invitation_input(&state.invitation_input.get_cloned()) {
                        Some(token) => {
                            crate::session::begin_invitation(state.clone(), token);
                        }
                        None => state.note.set("Вставь корректную ссылку или код приглашения".to_owned()),
                    }
                }),
            ))
        }))
        .child(html!("div", {
            .class(styles::note())
            .text_signal(state.note.signal_cloned())
        }))
        .child(html!("button", {
            .class(styles::secondary())
            .text("Вход администратора")
            .event(|_: events::Click| routing::go_to_url("/#/admin"))
        }))
    })
}
