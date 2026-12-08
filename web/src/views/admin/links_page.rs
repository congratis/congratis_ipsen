//! Админка: страница «Ссылки кампании» — постоянные личные ссылки, активность участников
//! и перевыпуск. Доступна на любой фазе: анонимность голосования касается участников,
//! администратор видит всё.

use super::email_export::invitations_zip;
use crate::api::admin as admin_api;
use crate::browser::{aria_bool, confirm, copy_text, download_bytes, download_text, invite_url};
use crate::data::{load_campaign_links, load_campaigns};
use crate::dialog::open_admin_dialog;
use crate::models::{CampaignItemState, CampaignLinks, InvitationLink, InvitationLinkItem};
use crate::prelude::*;
use crate::state::{AppState, Remote};
use crate::styles;
use crate::util::{run, set_note, TaskScope};
use gloo_timers::future::TimeoutFuture;

/// Период фонового обновления страницы («онлайн»).
const REFRESH_MS: u32 = 15_000;
const TIP_MS: u32 = 1_800;
const AVATAR_TINTS: [&str; 4] = ["#DDE8E0", "#E8E1D0", "#DCE3EE", "#EADDDD"];

#[derive(Clone)]
struct Ctx {
    state: AppState,
    campaign_id: Rc<str>,
    /// Слот, для которого открыто меню.
    menu: Mutable<Option<i16>>,
    /// Слот, для которого показана подсказка «Ссылка скопирована».
    copied: Mutable<Option<i16>>,
    copy_tasks: TaskScope,
}

pub(crate) fn links_page(state: &AppState, campaign: &CampaignItemState) -> Dom {
    let campaign = campaign.clone();
    let campaign_id: Rc<str> = Rc::from(campaign.id.as_str());
    let ctx = Ctx {
        state: state.clone(),
        campaign_id: campaign_id.clone(),
        menu: Mutable::new(None),
        copied: Mutable::new(None),
        copy_tasks: TaskScope::default(),
    };

    html!("section", {
        .class(styles::lk_sheet())
        .attr("data-testid", "admin-links-page")
        .global_event(clone!(ctx => move |event: crate::dialog::AppKeyDown| {
            if event.key().as_deref() == Some("Escape") { ctx.menu.set(None); }
        }))
        .future(map_ref! {
            let selected_id = state.admin.selected_id.signal_cloned(),
            let refresh = state.admin.selection_refresh.signal() =>
                ((*selected_id).clone(), *refresh)
        }.map_future(clone!(state => move |(selected_id, _refresh): (Option<String>, ())| {
            let state = state.clone();
            async move {
                if let Some(campaign_id) = selected_id {
                    load_campaign_links(state, &campaign_id, true).await;
                }
            }
        })).for_each(|_| async {}))
        .future(clone!(state, campaign_id => async move {
            loop {
                TimeoutFuture::new(REFRESH_MS).await;
                if state.admin.selected_id.get_cloned().as_deref() == Some(campaign_id.as_ref()) {
                    load_campaign_links(state.clone(), campaign_id.as_ref(), false).await;
                }
            }
        }))
        .child(html!("div", {
            .class(styles::lk_top())
            .child(html!("div", {
                .child(html!("div", {.class(styles::lk_kicker()).text_signal(campaign.phase.signal().map(|phase| phase.stage_label()))}))
                .child(html!("h2", {.class(styles::lk_title()).text("Ссылки кампании")}))
                .child(html!("div", {
                    .class(styles::lk_subtitle())
                    .text_signal(map_ref! {
                        let remote = ctx.state.admin.campaign_links.signal_cloned(),
                        let campaign_name = campaign.name.signal_cloned() =>
                            match remote.data() {
                                Some(links) => subtitle(campaign_name, links),
                                None => campaign_name.clone(),
                            }
                    })
                }))
            }))
            .child(export_buttons(&ctx, campaign.name.clone()))
        }))
        .child(html!("div", {
            .class(styles::lk_table())
            .child_signal(ctx.state.admin.campaign_links.signal_cloned().map(clone!(ctx => move |remote| {
                Some(match remote {
                    Remote::Loading => message("Загружаем ссылки…"),
                    Remote::Failed(error) => message(&format!("Не удалось загрузить ссылки: {error}")),
                    Remote::Ready { data, .. } if data.items.is_empty() => {
                        message("Приглашений пока нет. Добавьте их на этапе написания поздравлений.")
                    }
                    Remote::Ready { data, .. } => table(&ctx, data),
                })
            })))
        }))
        .child(html!("div", {
            .class(styles::lk_foot())
            .text("Ссылка — личный ключ участника: по ней можно возвращаться с любого устройства, пока кампания активна. Сердце — сколько лайков участник уже поставил.")
        }))
    })
}

fn message(text: &str) -> Dom {
    html!("p", {.class(styles::lk_state()).attr("role", "status").text(text)})
}

fn subtitle(name: &str, links: &CampaignLinks) -> String {
    let total = links.items.len();
    let off = links.items.iter().filter(|item| item.revoked).count();
    let active = links
        .items
        .iter()
        .filter(|item| item.activated && !item.revoked)
        .count();
    format!("{name} · {active} из {total} приглашений активированы, {off} отключены")
}

fn table(ctx: &Ctx, links: CampaignLinks) -> Dom {
    let voting_open = links.phase != "writing";
    let limit = links.likes_limit;
    html!("div", {
        .child(html!("div", {
            .class(styles::lk_head())
            .attr("aria-hidden", "true")
            .children([
                html!("div", {}),
                html!("div", {.text("УЧАСТНИК")}),
                html!("div", {.text("ВХОДЫ")}),
                html!("div", {.child(heart("#5E6A62", "none", 16))}),
                html!("div", {.text("СТАТУС")}),
                html!("div", {}),
            ])
        }))
        .children(links.items.iter().map(|item| link_row(ctx, item, voting_open, limit)))
    })
}

fn display_name(item: &InvitationLinkItem) -> Option<String> {
    match (item.surname.as_deref(), item.first_name.as_deref()) {
        (Some(surname), Some(first)) if !surname.trim().is_empty() => {
            Some(format!("{surname} {first}"))
        }
        _ => None,
    }
}

fn day_month_time(timestamp: i64) -> String {
    let date = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(
        timestamp.saturating_mul(1000) as f64,
    ));
    format!(
        "{:02}.{:02}, {:02}:{:02}",
        date.get_date(),
        date.get_month() + 1,
        date.get_hours(),
        date.get_minutes()
    )
}

fn avatar(item: &InvitationLinkItem, name: Option<&str>) -> Dom {
    let number = item.ornament_number;
    if let (Some(file), Some(name)) = (item.avatar_filename.as_deref(), name) {
        return html!("img", {
            .class(styles::lk_avatar())
            .attr("src", &format!("/avatars/{file}"))
            .attr("alt", name)
            .attr("loading", "lazy")
            .attr("decoding", "async")
        });
    }
    match (item.surname.as_deref(), item.first_name.as_deref()) {
        (Some(surname), Some(first)) if name.is_some() => {
            let initials = format!(
                "{}{}",
                surname.chars().next().unwrap_or('?'),
                first.chars().next().unwrap_or('?')
            )
            .to_uppercase();
            html!("div", {
                .class(styles::lk_avatar())
                .style("background", AVATAR_TINTS[(number.max(1) as usize - 1) % AVATAR_TINTS.len()])
                .attr("aria-hidden", "true")
                .text(&initials)
            })
        }
        _ => html!("div", {
            .class(styles::lk_avatar_empty())
            .attr("aria-hidden", "true")
            .text(&format!("№{number}"))
        }),
    }
}

fn sub_line(item: &InvitationLinkItem) -> String {
    let number = item.ornament_number;
    if item.revoked {
        return format!("Слот {number} · приглашение отозвано");
    }
    match item.last_entry_at.or(item.activated_at) {
        Some(timestamp) if item.activated => {
            format!("Слот {number} · вход {}", day_month_time(timestamp))
        }
        _ => format!("Слот {number} · ещё не входил(а)"),
    }
}

fn link_row(ctx: &Ctx, item: &InvitationLinkItem, voting_open: bool, limit: u32) -> Dom {
    let number = item.ornament_number;
    let name = display_name(item);
    let label = name.clone().unwrap_or_else(|| format!("слот {number}"));
    let (chip_text, chip_tone) = if item.revoked {
        ("Отключена", "off")
    } else if item.activated {
        ("Активирована", "ok")
    } else {
        ("Не активирована", "wait")
    };
    let likes = if voting_open && !item.revoked {
        Some(format!("{} из {limit}", item.likes_given))
    } else {
        None
    };
    html!("div", {
        .class(styles::lk_row())
        .attr("data-testid", "admin-link-row")
        .attr("data-slot", &number.to_string())
        .child(avatar(item, name.as_deref()))
        .child(html!("div", {
            .class(styles::lk_who())
            .child(html!("div", {
                .class(styles::lk_name(name.is_none()))
                .text(&name.clone().unwrap_or_else(|| format!("Слот {number}")))
            }))
            .child(html!("div", {.class(styles::lk_sub()).text(&sub_line(item))}))
        }))
        .child(html!("div", {
            .class(styles::lk_cell())
            .child(html!("b", {.style("color", "#1F2A24").style("font-weight", "600").text(&item.entry_count.to_string())}))
        }))
        .child(html!("div", {
            .class(styles::lk_cell())
            .apply(|builder| match &likes {
                Some(text) => builder
                    .child(heart("#B4413A", "#B4413A", 16))
                    .child(html!("span", {.text(text)})),
                None => builder.child(html!("span", {.text("—")})),
            })
        }))
        .child(html!("div", {
            .class(styles::lk_cell())
            .child(html!("span", {.class(styles::lk_chip(chip_tone)).text(chip_text)}))
        }))
        .child(actions(ctx, item, &label))
        .child(html!("div", {
            .class(styles::lk_meta())
            .child(html!("span", {
                .class(styles::lk_pill())
                .text("Входов ")
                .child(html!("b", {.style("color", "#1F2A24").style("font-weight", "600").text(&item.entry_count.to_string())}))
            }))
            .apply_if(likes.is_some(), |builder| builder.child(html!("span", {
                .class(styles::lk_pill())
                .child(heart("#B4413A", "#B4413A", 14))
                .child(html!("span", {.text(likes.as_deref().unwrap_or_default())}))
            })))
            .apply_if(item.revoked, |builder| builder.child(html!("span", {
                .class(styles::lk_chip("off"))
                .text(chip_text)
            })))
        }))
        .child_signal(ctx.menu.signal().map(clone!(ctx, label => move |open| {
            (open == Some(number)).then(|| menu(&ctx, number, &label))
        })))
    })
}

fn actions(ctx: &Ctx, item: &InvitationLinkItem, label: &str) -> Dom {
    let number = item.ornament_number;
    let url = item.token.as_deref().map(invite_url);
    let copy_label = match (&url, item.revoked) {
        (Some(_), _) => format!("Скопировать ссылку: {label}"),
        (None, true) => format!("Скопировать ссылку: {label} (отключена)"),
        (None, false) => format!("Скопировать ссылку: {label} (недоступна, перевыпустите)"),
    };
    html!("div", {
        .class(styles::lk_actions())
        .child_signal(ctx.copied.signal().map(move |copied| {
            (copied == Some(number)).then(|| html!("span", {
                .class(styles::lk_tip())
                .attr("role", "status")
                .text("Ссылка скопирована")
            }))
        }))
        .child(html!("button", {
            .class(styles::lk_icon_button())
            .attr("type", "button")
            .attr("aria-label", &copy_label)
            .apply_if(url.is_none(), |builder| builder.attr("disabled", ""))
            .child(line_icon(&[
                "M9 9h10.5A1.5 1.5 0 0 1 21 10.5v9a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 9 19.5V9z",
                "M5 15H4.5A1.5 1.5 0 0 1 3 13.5v-9A1.5 1.5 0 0 1 4.5 3h9A1.5 1.5 0 0 1 15 4.5V5",
            ], 20))
            .event(clone!(ctx => move |_: events::Click| {
                let Some(url) = url.clone() else { return };
                let tasks = ctx.copy_tasks.clone();
                let copied = ctx.copied.clone();
                let note = ctx.state.note.clone();
                tasks.spawn(async move {
                    if copy_text(&url).await {
                        copied.set(Some(number));
                        TimeoutFuture::new(TIP_MS).await;
                        if copied.get() == Some(number) { copied.set(None); }
                    } else {
                        note.set("Автоматическое копирование недоступно: скачайте ссылки в CSV.".to_owned());
                    }
                });
            }))
        }))
        .child(html!("button", {
            .class(styles::lk_icon_button())
            .attr("type", "button")
            .attr("aria-label", &format!("Меню ссылки: {label}"))
            .attr("aria-haspopup", "menu")
            .attr_signal("aria-expanded", aria_bool(ctx.menu.signal().map(move |open| open == Some(number))))
            .style_signal("background", ctx.menu.signal().map(move |open| (open == Some(number)).then_some("#EDEBE2")))
            .apply_if(item.revoked, |builder| builder.attr("disabled", ""))
            .child(line_icon(&["M4 7h16", "M4 12h16", "M4 17h16"], 20))
            .event(clone!(ctx => move |_: events::Click| {
                let next = if ctx.menu.get() == Some(number) { None } else { Some(number) };
                ctx.menu.set(next);
            }))
        }))
    })
}

/// Меню строки: popover на десктопе и нижний лист на мобильном (переключает CSS).
fn menu(ctx: &Ctx, number: i16, label: &str) -> Dom {
    let reissue_icon = || line_icon(&["M20 11a8 8 0 1 0-2.3 5.7", "M20 4v7h-7"], 20);
    let hint = "Прежняя ссылка и вход на другом устройстве перестанут работать";
    let label = label.to_owned();
    let do_reissue = clone!(ctx, label => move || {
        ctx.menu.set(None);
        reissue(&ctx, number, &label);
    });
    html!("div", {
        .style("display", "contents")
        .child(html!("button", {
            .class(styles::lk_backdrop())
            .attr("type", "button")
            .attr("tabindex", "-1")
            .attr("aria-hidden", "true")
            .event(clone!(ctx => move |_: events::Click| ctx.menu.set(None)))
        }))
        .child(html!("div", {
            .class(styles::lk_menu())
            .attr("role", "menu")
            .child(html!("button", {
                .class(styles::lk_menu_item())
                .attr("type", "button")
                .attr("role", "menuitem")
                .child(reissue_icon())
                .text("Перевыпустить ссылку")
                .event(clone!(do_reissue => move |_: events::Click| do_reissue()))
            }))
            .child(html!("div", {.class(styles::lk_menu_hint()).text(hint)}))
        }))
        .child(html!("div", {
            .class(styles::lk_sheet_overlay())
            .event(clone!(ctx => move |_: events::Click| ctx.menu.set(None)))
            .child(html!("div", {
                .class(styles::lk_sheet_panel())
                .attr("role", "dialog")
                .attr("aria-label", &format!("Ссылка: {label}"))
                .event(|event: events::Click| event.stop_propagation())
                .child(html!("div", {.class(styles::lk_sheet_handle())}))
                .child(html!("div", {
                    .style("font-size", "16px")
                    .style("font-weight", "600")
                    .text(&format!("{label} · слот {number}"))
                }))
                .child(html!("button", {
                    .class(styles::lk_sheet_button(false))
                    .attr("type", "button")
                    .child(reissue_icon())
                    .text("Перевыпустить ссылку")
                    .event(clone!(do_reissue => move |_: events::Click| do_reissue()))
                }))
                .child(html!("div", {.class(styles::lk_hint()).style("padding", "0 4px").text(hint)}))
                .child(html!("button", {
                    .class(styles::lk_sheet_button(true))
                    .attr("type", "button")
                    .text("Отмена")
                    .event(clone!(ctx => move |_: events::Click| ctx.menu.set(None)))
                }))
            }))
        }))
    })
}

fn reissue(ctx: &Ctx, number: i16, label: &str) {
    if !confirm(&format!(
        "Перевыпустить ссылку: {label}? Прежняя ссылка и вход на другом устройстве перестанут работать."
    )) {
        return;
    }
    let csrf = ctx.state.csrf();
    let Some(session) = ctx.state.authenticated_session() else {
        return;
    };
    let campaign_id = ctx.campaign_id.clone();
    run(&ctx.state, move |current| async move {
        let result = admin_api::reissue(&campaign_id, number, &csrf).await;
        if !current.is_authenticated_session(&session) {
            return Ok(None);
        }
        let issued = result?;
        if current.admin.selected_id.get_cloned().as_deref() == Some(campaign_id.as_ref()) {
            current.admin.refresh_selection();
        }
        let refresh_state = current.clone();
        current.session_tasks.clone().spawn(async move {
            load_campaigns(refresh_state).await;
        });
        // The reissue token is only returned once; always show it immediately.
        current.admin.invite_urls.set(vec![InvitationLink {
            ornament_number: number,
            url: invite_url(&issued.token),
        }]);
        open_admin_dialog(&current, "admin-links-dialog");
        Ok(None)
    });
}

fn export_buttons(ctx: &Ctx, campaign_name: Mutable<String>) -> Dom {
    html!("div", {
        .style("display", "flex")
        .style("flex-wrap", "wrap")
        .style("gap", "10px")
        .child(csv_button(ctx))
        .child(outlook_button(ctx, campaign_name))
        .child(html!("span", {
            .style("max-width", "290px")
            .style("font-size", "12px")
            .style("line-height", "1.4")
            .style("color", "#66736B")
            .text("Файлы .eml надёжнее всего открываются как черновики в классическом Outlook для Windows. Новый Outlook и Outlook для Mac могут работать иначе.")
        }))
    })
}

fn outlook_button(ctx: &Ctx, campaign_name: Mutable<String>) -> Dom {
    html!("button", {
        .class(styles::lk_primary())
        .attr("type", "button")
        .text("Письма Outlook (.zip)")
        .event(clone!(ctx => move |_: events::Click| {
            let links = ctx.state.admin.campaign_links.lock_ref().data().cloned();
            let Some(links) = links else {
                set_note(&ctx.state, "Ссылки ещё загружаются.");
                return;
            };
            let invitations = links.items.iter()
                .filter(|item| !item.revoked)
                .filter_map(|item| item.token.as_deref().map(|token| InvitationLink {
                    ornament_number: item.ornament_number,
                    url: invite_url(token),
                }))
                .collect::<Vec<_>>();
            if invitations.is_empty() {
                set_note(&ctx.state, "Нет доступных персональных ссылок для экспорта. Перевыпустите приглашения для нужных шаров.");
                return;
            }
            let archive = invitations_zip(&campaign_name.get_cloned(), &invitations);
            if !download_bytes("congratis-invitations.zip", &archive) {
                set_note(&ctx.state, "Не удалось скачать архив писем Outlook.");
            }
        }))
    })
}

fn csv_button(ctx: &Ctx) -> Dom {
    html!("button", {
        .class(styles::lk_primary())
        .attr("type", "button")
        .child(line_icon(&["M12 4v11", "M7 11l5 5 5-5", "M5 20h14"], 18))
        .text("Скачать ссылки CSV")
        .event(clone!(ctx => move |_: events::Click| {
            let links = ctx.state.admin.campaign_links.lock_ref().data().cloned();
            let Some(links) = links else {
                set_note(&ctx.state, "Ссылки ещё загружаются.");
                return;
            };
            if !download_text("congratis-links.csv", &links_csv(&links.items)) {
                set_note(&ctx.state, "Не удалось скачать CSV.");
            }
        }))
    })
}

/// CSV для рассылки: BOM для Excel; ячейки экранированы и защищены от формул.
pub(crate) fn links_csv(items: &[InvitationLinkItem]) -> String {
    let mut out = String::from("\u{feff}ornament_number,name,status,entries,likes_given,url\n");
    for item in items {
        let status = if item.revoked {
            "disabled"
        } else if item.activated {
            "activated"
        } else {
            "not_activated"
        };
        let url = item.token.as_deref().map(invite_url).unwrap_or_default();
        out.push_str(&format!(
            "{},{},{status},{},{},{}\n",
            item.ornament_number,
            csv_cell(&display_name(item).unwrap_or_default()),
            item.entry_count,
            item.likes_given,
            csv_cell(&url),
        ));
    }
    out
}

fn csv_cell(value: &str) -> String {
    let guarded = if value.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{value}")
    } else {
        value.to_owned()
    };
    if guarded.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", guarded.replace('"', "\"\""))
    } else {
        guarded
    }
}

fn heart(stroke: &str, fill: &str, size: u32) -> Dom {
    svg!("svg", {
        .attr("width", &size.to_string())
        .attr("height", &size.to_string())
        .attr("viewBox", "0 0 24 24")
        .attr("fill", fill)
        .attr("stroke", stroke)
        .attr("stroke-width", "2")
        .attr("stroke-linejoin", "round")
        .attr("role", "img")
        .attr("aria-label", "Лайки")
        .attr("style", "flex:none")
        .child(svg!("path", {
            .attr("d", "M19 14c1.49-1.46 3-3.21 3-5.5A5.5 5.5 0 0 0 16.5 3c-1.76 0-3 .5-4.5 2-1.5-1.5-2.74-2-4.5-2A5.5 5.5 0 0 0 2 8.5c0 2.3 1.5 4.05 3 5.5l7 7Z")
        }))
    })
}

fn line_icon(paths: &[&'static str], size: u32) -> Dom {
    svg!("svg", {
        .attr("width", &size.to_string())
        .attr("height", &size.to_string())
        .attr("viewBox", "0 0 24 24")
        .attr("fill", "none")
        .attr("stroke", "currentColor")
        .attr("stroke-width", "1.8")
        .attr("stroke-linecap", "round")
        .attr("stroke-linejoin", "round")
        .attr("aria-hidden", "true")
        .attr("style", "flex:none")
        .children(paths.iter().map(|d| svg!("path", {.attr("d", *d)})))
    })
}

#[cfg(test)]
mod tests {
    use super::csv_cell;

    #[test]
    fn csv_cells_escape_quotes_and_delimiters() {
        assert_eq!(csv_cell("Ada, Grace"), "\"Ada, Grace\"");
        assert_eq!(csv_cell("Ada \"Countess\""), "\"Ada \"\"Countess\"\"\"");
    }

    #[test]
    fn csv_cells_neutralize_spreadsheet_formulas() {
        assert_eq!(csv_cell("=1+1"), "'=1+1");
        assert_eq!(csv_cell("+cmd"), "'+cmd");
        assert_eq!(csv_cell("-2"), "'-2");
        assert_eq!(csv_cell("@SUM(A1:A2)"), "'@SUM(A1:A2)");
        assert_eq!(csv_cell("\tformula"), "'\tformula");
        assert_eq!(csv_cell("\rformula"), "\"'\rformula\"");
    }

    #[test]
    fn ordinary_csv_cells_are_not_modified() {
        assert_eq!(csv_cell("Participant One"), "Participant One");
        assert_eq!(
            csv_cell("https://example.test/invite"),
            "https://example.test/invite"
        );
    }
}
