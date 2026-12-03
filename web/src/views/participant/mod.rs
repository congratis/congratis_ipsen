//! Экран участника (ёлка, лента, лидерборд).

mod activity;
mod cta;
mod feed;
mod greeting_dialog;
mod hello;
mod hero;
mod presentation;
mod progress;
mod scene;
mod toolbar;
mod voting;
mod writing;

use crate::prelude::*;
use crate::state::AppState;
use crate::styles;
use crate::views::components::ipsen_brand;
use crate::views::submission_form::submission_dialog;

/// Номер собственного шара участника (`None` для администратора).
pub(crate) fn own_ornament(user: &User) -> Option<i16> {
    (user.role.is_participant())
        .then(|| user.subject_id.parse::<i16>().ok())
        .flatten()
}

pub(crate) fn participant_tree(state: AppState, user: User) -> Dom {
    let is_mine = user.role.is_participant();
    // Шторка на мобильном: локальное состояние экрана, не поле `AppState`.
    let sheet_open = Mutable::new(false);
    html!("main", {
        .attr("tabindex", "-1")
        .attr_signal("data-phase", state.greetings_projection.signal_cloned().map(|projection| {
            projection.map(|response| response.phase().as_str()).unwrap_or("unknown")
        }))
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
                .attr("id", "participant-sidebar")
                .class(styles::participant_sidebar())
                .child(sheet_handle(&sheet_open))
                .child_signal(state.greetings_projection.signal_cloned().map(clone!(state, user => move |projection| {
                    let writing_phase = user.role.is_participant()
                        && matches!(&projection, Some(congratis_api_types::greetings::GreetingsResponse::Writing { .. }));
                    let voting_phase = user.role.is_participant()
                        && matches!(&projection, Some(congratis_api_types::greetings::GreetingsResponse::Voting { .. }));
                    let presentation_phase = user.role.is_participant()
                        && matches!(&projection, Some(congratis_api_types::greetings::GreetingsResponse::Presentation { .. }));
                    Some(sidebar_content(
                        &state,
                        &user,
                        projection.is_some(),
                        writing_phase,
                        voting_phase,
                        presentation_phase,
                    ))
                })))
            }))
        }))
        .child_signal(greeting_dialog::greeting_dialog(&state))
        .child_signal(submission_dialog(&state))
        .child_signal(presentation::presentation_dialog(&state))
    })
}

fn sidebar_content(
    state: &AppState,
    user: &User,
    phase_ready: bool,
    writing_phase: bool,
    voting_phase: bool,
    presentation_phase: bool,
) -> Dom {
    let default_phase = phase_ready && !writing_phase && !voting_phase && !presentation_phase;
    html!("div", {
        .children(hero::hero(state))
        .child(toolbar::toolbar(state, user))
        .apply_if(writing_phase, |builder| {
            builder.child(writing::writing_panel(state, user))
        })
        .apply_if(voting_phase, |builder| {
            builder.child(voting::voting_panel(state))
        })
        .apply_if(presentation_phase, |builder| {
            builder.child(presentation::presentation_panel(state))
        })
        .apply_if(default_phase, |builder| {
            builder
                .child(feed::greeting_feed(state, user))
                .child(cta::cta_panel(state, user))
        })
        .apply_if(!phase_ready, |builder| {
            builder.child(html!("p", {
                .class(styles::muted())
                .text("Загружаем состояние кампании…")
            }))
        })
        .child(activity::activity_feed(state))
        .child(html!("div", {
            .class(styles::note())
            .text_signal(state.note.signal_cloned())
        }))
        .child(html!("footer", {
            .text("С теплом и верой в маленькие чудеса ✨")
        }))
    })
}

fn sheet_handle(open: &Mutable<bool>) -> Dom {
    html!("button", {
        .class(styles::sheet_handle())
        .attr("type", "button")
        .attr("data-testid", "sheet-handle")
        .attr("aria-controls", "participant-sidebar")
        .attr_signal("aria-expanded", crate::browser::aria_bool(open.signal()))
        .attr_signal("aria-label", open.signal().map(|o| if o { "Свернуть панель" } else { "Развернуть панель" }))
        .child(html!("span", {.class(styles::sheet_handle_bar())}))
        .event(clone!(open => move |_: events::Click| open.set(!open.get())))
    })
}
