//! Диалог «Ссылки готовы»: личные ссылки показываются только при выпуске.

use super::email_export::invitations_zip;
use crate::browser::{copy_text, download_bytes, download_text};
use crate::dialog::close_admin_dialog;
use crate::models::InvitationLink;
use crate::prelude::*;
use crate::state::AppState;
use crate::styles;
use crate::util::TaskScope;

/// Сколько ссылок видно сразу; остальные доступны в «Копировать все» и CSV.
const PREVIEW: usize = 5;

/// Локальные состояния диалога сгруппированы по жизненному циклу UI.
struct LinksDialogState {
    saved: Mutable<bool>,
    expanded: Mutable<bool>,
    copied: Mutable<Option<String>>,
    notice: Mutable<Option<&'static str>>,
    tasks: TaskScope,
}

impl LinksDialogState {
    fn new(total: usize) -> Self {
        Self {
            saved: Mutable::new(false),
            expanded: Mutable::new(total <= PREVIEW),
            copied: Mutable::new(None),
            notice: Mutable::new(None),
            tasks: TaskScope::default(),
        }
    }
}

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
         Ссылка личная и многоразовая: не пересылайте её другим. При необходимости по ней можно войти повторно.\n\n{}",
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
    tasks: &TaskScope,
) -> Dom {
    html!("button", {
        .class(class)
        .attr("type", "button")
        .text_signal(copied.signal_cloned().map(clone!(key => move |current| {
            if current.as_deref() == Some(key.as_str()) { "Скопировано" } else { label }
        })))
        .event(clone!(copied, notice, key, tasks => move |_: events::Click| {
            let copied = copied.clone();
            let notice = notice.clone();
            let key = key.clone();
            let text = text.clone();
            tasks.spawn(async move {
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

fn link_row(dialog: &LinksDialogState, link: &InvitationLink) -> Dom {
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
            &dialog.copied,
            &dialog.notice,
            format!("row-{number}"),
            "Копировать",
            link.url.clone(),
            styles::adm_item_button(),
            &dialog.tasks,
        ))
    })
}

fn header(total: usize) -> Dom {
    html!("div", {
        .child(html!("div", {.class(styles::kicker_center()).text("INVITATIONS READY")}))
        .child(html!("h2", {
            .class(styles::adm_create_title())
            .attr("id", "admin-links-title")
            .text("Ссылки готовы")
        }))
        .child(html!("p", {
            .class(styles::muted())
            .text(&format!("Выдано личных приглашений: {total}. Скопируйте и сохраните ссылки сейчас; позже они доступны во вкладке «Ссылки» (если кнопка копирования там недоступна — перевыпустите приглашение)."))
        }))
    })
}

fn actions(
    dialog: Rc<LinksDialogState>,
    campaign_name: String,
    links: Rc<Vec<InvitationLink>>,
) -> Dom {
    let notice_state = dialog.clone();
    html!("div", {
        .class(styles::adm_links_actions())
        .child(copy_button(
            &dialog.copied,
            &dialog.notice,
            "all".to_owned(),
            "Копировать все",
            links_lines(&links),
            styles::adm_item_button(),
            &dialog.tasks,
        ))
        .child(html!("button", {
            .class(styles::adm_item_button())
            .attr("type", "button")
            .text("Скачать CSV")
            .event(clone!(links, notice_state => move |_: events::Click| {
                if !download_text("congratis-invitations.csv", &links_csv(&links)) {
                    notice_state.notice.set(Some("Не удалось скачать CSV: скопируйте ссылки кнопкой «Копировать все»."));
                }
            }))
        }))
        .child(html!("button", {
            .class(styles::adm_item_button())
            .attr("type", "button")
            .text("Скачать письма Outlook (.zip)")
            .event(clone!(links, notice_state, campaign_name => move |_: events::Click| {
                let archive = invitations_zip(&campaign_name, links.as_ref());
                if !download_bytes("congratis-invitations.zip", &archive) {
                    notice_state.notice.set(Some("Не удалось скачать архив писем Outlook."));
                }
            }))
        }))
        .child(copy_button(
            &dialog.copied,
            &dialog.notice,
            "mailing".to_owned(),
            "Текст для рассылки",
            mailing_text(&links),
            styles::adm_item_button(),
            &dialog.tasks,
        ))
    })
}

fn notice(dialog: &LinksDialogState) -> Dom {
    html!("div", {
        .child_signal(dialog.notice.signal().map(|message| {
            message.map(|message| html!("p", {
                .class(styles::adm_notice())
                .attr("role", "status")
                .text(message)
            }))
        }))
    })
}

fn links_list(dialog: Rc<LinksDialogState>, links: Rc<Vec<InvitationLink>>) -> Dom {
    html!("div", {
        .style("display", "contents")
        .child_signal(dialog.expanded.signal().map(clone!(links, dialog => move |all| {
            let shown = if all { links.len() } else { PREVIEW.min(links.len()) };
            Some(html!("div", {
                .attr("id", "invitation-links-list")
                .children(links.iter().take(shown).map(|link| link_row(&dialog, link)))
            }))
        })))
        .apply_if(links.len() > PREVIEW, |builder| builder.child(html!("button", {
            .class(styles::adm_item_button())
            .attr("type", "button")
            .attr("aria-controls", "invitation-links-list")
            .attr_signal("aria-expanded", crate::browser::aria_bool(dialog.expanded.signal()))
            .text_signal(dialog.expanded.signal().map(clone!(links => move |all| {
                if all {
                    "Скрыть дополнительные ссылки".to_owned()
                } else {
                    format!("Показать ещё {} ссылок", links.len() - PREVIEW)
                }
            })))
            .event(clone!(dialog => move |_: events::Click| dialog.expanded.set(!dialog.expanded.get())))
        })))
    })
}

fn confirm_footer(state: AppState, dialog: Rc<LinksDialogState>) -> Dom {
    html!("div", {
        .style("display", "contents")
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
                .event(clone!(dialog => move |event: events::Change| {
                    if let Some(checked) = crate::browser::checked(&event) {
                        dialog.saved.set(checked);
                    }
                }))
            }))
            .child(html!("span", {.text("Я скопировал и сохранил все ссылки. Понимаю, что позже восстановить их будет нельзя.")}))
        }))
        .child(html!("button", {
            .class(styles::primary_block(18))
            .attr("type", "button")
            .prop_signal("disabled", dialog.saved.signal().map(|saved| !saved))
            .text("Готово")
            .event(clone!(state, dialog => move |_: events::Click| {
                if !dialog.saved.get() { return; }
                state.admin.invite_urls.set(Vec::new());
                close_admin_dialog(&state, "admin-links-dialog");
            }))
        }))
    })
}

pub(crate) fn links_dialog(
    state: &AppState,
    campaign_name: &str,
    links: Vec<InvitationLink>,
) -> Dom {
    let total = links.len();
    let dialog = Rc::new(LinksDialogState::new(total));
    let dialog_state = state.clone();
    let links = Rc::new(links);
    crate::views::components::modal(
        crate::views::components::ModalCfg {
            id: "admin-links-dialog",
            title_id: "admin-links-title",
            close_label: None,
            on_close: Some(Box::new(clone!(state => move || {
                close_admin_dialog(&state, "admin-links-dialog");
            }))),
            on_removed: Some(Box::new(clone!(state => move || {
                crate::dialog::restore_dialog_focus(&state);
            }))),
            block_escape: true,
        },
        move |_close_button| {
            html!("section", {
                .class(styles::adm_dialog_box())
                .style("width", "min(100%,640px)")
                .child(header(total))
                .child(actions(dialog.clone(), campaign_name.to_owned(), links.clone()))
                .child(notice(&dialog))
                .child(links_list(dialog.clone(), links.clone()))
                .child(confirm_footer(dialog_state.clone(), dialog.clone()))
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
