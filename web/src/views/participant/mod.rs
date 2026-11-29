//! Экран участника (ёлка, лента, лидерборд).

mod cta;
mod feed;
mod greeting_dialog;
mod hello;
mod hero;
mod presentation;
mod progress;
mod scene;
mod toolbar;

use crate::prelude::*;
use crate::state::AppState;
use crate::styles;
use crate::views::components::ipsen_brand;

/// Номер собственного шара участника (`None` для администратора).
pub(crate) fn own_ornament(user: &User) -> Option<i16> {
    (user.role == "participant")
        .then(|| user.subject_id.parse::<i16>().ok())
        .flatten()
}

pub(crate) fn participant_tree(state: AppState, user: User) -> Dom {
    let is_mine = user.role == "participant";
    // Шторка на мобильном: локальное состояние экрана, не поле `AppState`.
    let sheet_open = Mutable::new(false);
    html!("main", {
        .class(styles::participant_shell())
        .apply_if(is_mine, |b| b.child(ipsen_brand()))
        .child(html!("div", {
            .class(styles::participant_layout())
            .style_signal("--stage-h", sheet_open.signal().map(|open| open.then_some("20dvh")))
            .child(html!("section", {
                .class(styles::participant_stage())
                .child(scene::tree_frame(&state, &user))
            }))
            .child(html!("aside", {
                .class(styles::participant_sidebar())
                .child(sheet_handle(&sheet_open))
                .children(hero::hero(&state))
                .child(toolbar::toolbar(&state, &user))
                .child(feed::greeting_feed(&state, &user))
                .child(cta::cta_panel(&state, &user))
                .child(legend())
                .child(html!("div", {.class(styles::note()).text_signal(state.note.signal_cloned())}))
                .child(html!("footer", {.text("С теплом и верой в маленькие чудеса ✨")}))
            }))
        }))
        .child_signal(greeting_dialog::greeting_dialog(&state))
        .child_signal(presentation::presentation_dialog(&state))
    })
}

fn sheet_handle(open: &Mutable<bool>) -> Dom {
    html!("button", {
        .class(styles::sheet_handle())
        .attr("type", "button")
        .attr("data-testid", "sheet-handle")
        .attr_signal("aria-expanded", open.signal().map(|o| if o { "true" } else { "false" }))
        .attr_signal("aria-label", open.signal().map(|o| if o { "Свернуть панель" } else { "Развернуть панель" }))
        .child(html!("span", {.class(styles::sheet_handle_bar())}))
        .event(clone!(open => move |_: events::Click| open.set(!open.get())))
    })
}

fn legend() -> Dom {
    let item = |filled: bool, label: &'static str| {
        html!("span", {
            .class(styles::legend_item())
            .child(html!("i", {.class(styles::dot(filled))}))
            .text(label)
        })
    };
    html!("div", {
        .class(styles::legend())
        .child(item(false, "Свободный шар"))
        .child(item(true, "Опубликованное поздравление"))
    })
}
