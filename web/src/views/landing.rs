//! Лендинг и экран загрузки.

use crate::prelude::*;
use crate::route::parse_invitation_input;
use crate::state::AppState;
use crate::styles;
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

pub(crate) fn landing_screen(state: AppState) -> Dom {
    let invitation_input = Mutable::new(String::new());
    html!("main", {
        .class(styles::shell(false))
        .child(html!("div", {.class(styles::eyebrow()).text("A LITTLE CHRISTMAS MAGIC")}))
        .child(html!("h1", {
            .text("Ёлка добрых ")
            .child(html!("span", {.text("пожеланий")}))
        }))
        .child(html!("div", {
            .class(styles::guest_online())
            .attr("aria-live", "polite")
            .child(html!("span", {
                .style("display", "inline-block")
                .style("width", "7px")
                .style("height", "7px")
                .style("margin-right", "7px")
                .style("border-radius", "50%")
                .style("background", "#77d69a")
                .style("box-shadow", "0 0 8px #77d69a")
                .attr("aria-hidden", "true")
            }))
            .text_signal(state.realtime.online_count.signal().map(|count| format!("{count} онлайн")))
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
                    .attr("alt", "Новогодняя ёлка")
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
            .style("width", "min(100%,520px)")
            .style("margin", "0 auto")
            .style("padding", "24px")
            .style("border", "1px solid var(--line)")
            .style("border-radius", "18px")
            .style("background", "#071e19d9")
            .child(html!("h2", {
                .style("margin", "0 0 8px")
                .style("font", "600 24px 'Playfair Display',serif")
                .style("color", "var(--gold)")
                .text("У тебя есть приглашение?")
            }))
            .child(html!("p", {
                .style("margin", "0 0 16px")
                .style("color", "#c3d5c9")
                .style("font-size", "14px")
                .style("line-height", "1.5")
                .text("Вставь персональную ссылку или код приглашения, чтобы открыть ёлку команды.")
            }))
            .child(html!("label", {
                .style("display", "block")
                .style("text-align", "left")
                .style("margin", "0 0 12px")
                .text("Ссылка или код приглашения")
                .child(html!("input", {
                    .attr("type", "text")
                    .attr("autocomplete", "off")
                    .attr("placeholder", "Вставь ссылку или 64-значный код")
                    .attr("aria-label", "Ссылка или код приглашения")
                    .prop("value", &invitation_input.get_cloned())
                    .event(clone!(invitation_input => move |event: events::Input| {
                        if let Some(input) = event.target().and_then(|target| target.dyn_into::<HtmlInputElement>().ok()) {
                            invitation_input.set(input.value());
                        }
                    }))
                }))
            }))
            .child(html!("button", {
                .class(styles::primary_block(4))
                .attr("type", "button")
                .text("Открыть приглашение")
                .event(clone!(state, invitation_input => move |_: events::Click| {
                    match parse_invitation_input(&invitation_input.get_cloned()) {
                        Some(token) => routing::go_to_url(&format!("/#/invite={token}")),
                        None => state.note.set("Вставь корректную ссылку или код приглашения".to_owned()),
                    }
                }))
            }))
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
