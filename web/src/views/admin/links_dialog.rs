//! Диалог «Ссылки готовы»: одноразовые ссылки показываются один раз.

use crate::browser::{copy_text, download_text};
use crate::dialog::close_dialog;
use crate::models::InvitationLink;
use crate::prelude::*;
use crate::state::AppState;
use crate::styles;

/// Сколько ссылок видно сразу; остальные доступны в «Копировать все» и CSV.
const PREVIEW: usize = 5;

/// CSV со ссылками: BOM для Excel, заголовок, строка на шар.
pub(crate) fn links_csv(links: &[InvitationLink]) -> String {
    let mut out = String::from("\u{feff}ornament_number,url\n");
    for link in links {
        out.push_str(&format!("{},{}\n", link.ornament_number, link.url));
    }
    out
}

/// Все ссылки по одной на строку: для вставки в письмо или чат.
pub(crate) fn links_lines(links: &[InvitationLink]) -> String {
    links
        .iter()
        .map(|link| format!("Шар №{}: {}", link.ornament_number, link.url))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Текст для рассылки: приветствие и список ссылок.
pub(crate) fn mailing_text(links: &[InvitationLink]) -> String {
    format!(
        "Здравствуйте! Вас приглашают на ёлку добрых пожеланий.\n\
         Ссылка личная и одноразовая: откройте её сами и не пересылайте другим.\n\n{}",
        links_lines(links)
    )
}

fn copy_button(
    copied: &Mutable<Option<String>>,
    notice: &Mutable<Option<&'static str>>,
    key: String,
    label: &'static str,
    text: String,
    class: String,
) -> Dom {
    html!("button", {
        .class(class)
        .attr("type", "button")
        .text_signal(copied.signal_cloned().map(clone!(key => move |current| {
            if current.as_deref() == Some(key.as_str()) { "Скопировано" } else { label }
        })))
        .event(clone!(copied, notice, key => move |_: events::Click| {
            let copied = copied.clone();
            let notice = notice.clone();
            let key = key.clone();
            let text = text.clone();
            spawn_local(async move {
                if copy_text(&text).await {
                    notice.set(None);
                    copied.set(Some(key));
                } else {
                    notice.set(Some("Автоматическое копирование недоступно: выделите ссылку в поле и скопируйте вручную."));
                }
            });
        }))
    })
}

fn link_row(
    copied: &Mutable<Option<String>>,
    notice: &Mutable<Option<&'static str>>,
    link: &InvitationLink,
) -> Dom {
    let number = link.ornament_number;
    html!("div", {
        .class(styles::adm_link_row())
        .child(html!("span", {.text(&format!("Шар {number}"))}))
        .child(html!("input", {
            .class(styles::adm_link_input())
            .attr("type", "url")
            .attr("readonly", "")
            .attr("aria-label", &format!("Ссылка для шара №{number}"))
            .prop("value", &link.url)
            .event(|event: events::Click| {
                if let Some(input) = event.target().and_then(|target| target.dyn_into::<HtmlInputElement>().ok()) {
                    input.select();
                }
            })
        }))
        .child(copy_button(
            copied, notice,
            format!("row-{number}"), "Копировать", link.url.clone(),
            styles::adm_item_button(),
        ))
    })
}

pub(crate) fn links_dialog(state: &AppState, links: Vec<InvitationLink>) -> Dom {
    let total = links.len();
    let saved = Mutable::new(false);
    let expanded = Mutable::new(total <= PREVIEW);
    let copied = Mutable::new(None::<String>);
    let notice = Mutable::new(None::<&'static str>);
    let links = Rc::new(links);
    crate::views::components::modal(
        crate::views::components::ModalCfg {
            id: "admin-links-dialog".to_owned(),
            title_id: "admin-links-title".to_owned(),
            close_label: None,
            on_close: None,
            block_escape: true,
        },
        |_close_button| {
            html!("section", {
                .class(styles::adm_dialog_box())
                .style("width", "min(100%,640px)")
                .child(html!("div", {.class(styles::kicker_center()).text("INVITATIONS READY")}))
                .child(html!("h2", {
                    .class(styles::adm_create_title())
                    .attr("id", "admin-links-title")
                    .text("Ссылки готовы")
                }))
                .child(html!("p", {
                    .class(styles::muted())
                    .text(&format!("Выдано личных приглашений: {total}. Ссылки показываются только сейчас, после закрытия окна их можно будет лишь перевыпустить."))
                }))
                .child(html!("div", {
                    .class(styles::adm_links_actions())
                    .child(copy_button(
                        &copied, &notice,
                        "all".to_owned(), "Копировать все", links_lines(&links),
                        styles::adm_item_button(),
                    ))
                    .child(html!("button", {
                        .class(styles::adm_item_button())
                        .attr("type", "button")
                        .text("Скачать CSV")
                        .event(clone!(links, notice => move |_: events::Click| {
                            if !download_text("congratis-invitations.csv", &links_csv(&links)) {
                                notice.set(Some("Не удалось скачать CSV: скопируйте ссылки кнопкой «Копировать все»."));
                            }
                        }))
                    }))
                    .child(copy_button(
                        &copied, &notice,
                        "mailing".to_owned(), "Текст для рассылки", mailing_text(&links),
                        styles::adm_item_button(),
                    ))
                }))
                .child_signal(notice.signal().map(|message| {
                    message.map(|message| html!("p", {
                        .class(styles::adm_notice())
                        .attr("role", "status")
                        .text(message)
                    }))
                }))
                .child_signal(expanded.signal().map(clone!(links, copied, notice => move |all| {
                    let shown = if all { links.len() } else { PREVIEW.min(links.len()) };
                    Some(html!("div", {
                        .attr("id", "invitation-links-list")
                        .children(links.iter().take(shown).map(|link| link_row(&copied, &notice, link)))
                    }))
                })))
                .apply_if(total > PREVIEW, |b| b.child(html!("button", {
                    .class(styles::adm_item_button())
                    .attr("type", "button")
                    .attr("aria-controls", "invitation-links-list")
                    .attr_signal("aria-expanded", crate::browser::aria_bool(expanded.signal()))
                    .text_signal(expanded.signal().map(clone!(links => move |all| {
                        if all {
                            "Скрыть дополнительные ссылки".to_owned()
                        } else {
                            format!("Показать ещё {} ссылок", links.len() - PREVIEW)
                        }
                    })))
                    .event(clone!(expanded => move |_: events::Click| expanded.set(!expanded.get())))
                })))
                .child(html!("label", {
                    .style("display", "flex")
                    .style("align-items", "flex-start")
                    .style("gap", "10px")
                    .style("margin-top", "18px")
                    .style("color", "var(--cream)")
                    .child(html!("input", {
                        .attr("type", "checkbox")
                        .attr("aria-label", "Я сохранил все ссылки приглашения")
                        .style("width", "auto")
                        .style("margin-top", "2px")
                        .prop("checked", wasm_bindgen::JsValue::from_bool(false))
                        .event(clone!(saved => move |event: events::Change| {
                            if let Some(input) = event.target().and_then(|target| target.dyn_into::<HtmlInputElement>().ok()) {
                                saved.set(input.checked());
                            }
                        }))
                    }))
                    .child(html!("span", {.text("Я скопировал и сохранил все ссылки. Понимаю, что позже восстановить их будет нельзя.")}))
                }))
                .child(html!("button", {
                    .class(styles::primary_block(18))
                    .attr("type", "button")
                    .prop_signal("disabled", saved.signal().map(|saved| !saved))
                    .text("Готово")
                    .event(clone!(state, saved => move |_: events::Click| {
                        if !saved.get() { return; }
                        state.admin.invite_urls.set(Vec::new());
                        close_dialog(&state, "admin-links-dialog");
                    }))
                }))
            })
        },
    )
}

#[cfg(test)]
mod tests {
    use super::{links_csv, links_lines, mailing_text};
    use crate::models::InvitationLink;

    fn sample() -> Vec<InvitationLink> {
        vec![
            InvitationLink {
                ornament_number: 1,
                url: "https://x.test/#invite=aa".into(),
            },
            InvitationLink {
                ornament_number: 2,
                url: "https://x.test/#invite=bb".into(),
            },
        ]
    }

    #[test]
    fn csv_has_bom_header_and_row_per_link() {
        let csv = links_csv(&sample());
        assert!(csv.starts_with("\u{feff}ornament_number,url\n"));
        assert!(csv.contains("1,https://x.test/#invite=aa\n"));
        assert_eq!(csv.lines().count(), 3);
    }

    #[test]
    fn lines_and_mailing_contain_every_link() {
        let links = sample();
        let lines = links_lines(&links);
        assert_eq!(lines.lines().count(), 2);
        assert!(lines.contains("Шар №2: https://x.test/#invite=bb"));
        assert!(mailing_text(&links).ends_with(&lines));
    }
}
