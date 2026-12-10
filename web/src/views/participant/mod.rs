//! Экран участника (ёлка, лента, лидерборд).

mod activity;
mod cta;
mod feed;
mod greeting_dialog;
mod hello;
mod hero;
mod intent;
mod presentation;
mod progress;
mod scene;
mod toolbar;
mod voting;
mod writing;

use crate::ids::RosterSlot;
use crate::prelude::*;
use crate::state::AppState;
use crate::styles;
use crate::views::components::ipsen_brand;
use crate::views::submission_form::submission_dialog;

/// Номер собственного шара участника (`None` для администратора).
pub(crate) fn own_ornament(user: &User) -> Option<RosterSlot> {
    (user.role.is_participant())
        .then(|| user.subject_id.parse::<i16>().ok())
        .flatten()
        .map(RosterSlot::new)
}

pub(crate) fn participant_tree(state: AppState, user: User) -> Dom {
    let is_mine = user.role.is_participant();
    let role = user.role;
    // Шторка на мобильном: локальное состояние экрана, не поле `AppState`.
    let sheet_open = Mutable::new(false);
    let phase = state
        .phase_signal()
        .map(|phase| phase.map_or("unknown", |phase| phase.as_str()));
    let sidebar = state
        .greetings_projection
        .signal_ref(move |projection| sidebar_view(role, projection))
        .dedupe()
        .map(clone!(state, user => move |view| {
            Some(sidebar_content(&state, &user, view))
        }));
    html!("main", {
        .after_inserted(clone!(state => move |element| {
            crate::dialog::remember_dialog_fallback(&state, element);
        }))
        .after_removed(clone!(state => move |element| {
            crate::dialog::forget_dialog_fallback(&state, element);
        }))
        .attr("tabindex", "-1")
        .attr_signal("data-phase", phase)
        .class(styles::participant_shell())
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
                .child(html!("div", {
                    .class(styles::participant_sidebar_scroll())
                    .style("width", "100%")
                    .child(sheet_handle(&sheet_open))
                    // Логотип в потоке прокрутки: уезжает вместе с содержимым.
                    .apply_if(is_mine, |builder| builder.child(html!("div", {
                        .class(styles::participant_brand_slot())
                        .child(ipsen_brand())
                    })))
                    .child_signal(sidebar)
                }))
            }))
        }))
        .child_signal(greeting_dialog::greeting_dialog(&state))
        .child_signal(submission_dialog(&state))
        .child_signal(presentation::presentation_dialog(&state))
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SidebarView {
    Loading,
    Writing,
    Voting,
    Presentation,
    Feed,
}

fn sidebar_view(
    role: congratis_api_types::auth::Role,
    projection: &Option<congratis_api_types::greetings::GreetingsResponse>,
) -> SidebarView {
    match projection {
        None => SidebarView::Loading,
        Some(_) if !role.is_participant() => SidebarView::Feed,
        Some(congratis_api_types::greetings::GreetingsResponse::Writing { .. }) => {
            SidebarView::Writing
        }
        Some(congratis_api_types::greetings::GreetingsResponse::Voting { .. }) => {
            SidebarView::Voting
        }
        Some(congratis_api_types::greetings::GreetingsResponse::Presentation { .. }) => {
            SidebarView::Presentation
        }
    }
}

fn includes_activity_feed(view: SidebarView) -> bool {
    !matches!(view, SidebarView::Voting | SidebarView::Presentation)
}

fn sidebar_content(state: &AppState, user: &User, view: SidebarView) -> Dom {
    html!("div", {
        .children(hero::hero(state))
        .child(toolbar::toolbar(state, user))
        .child(match view {
            SidebarView::Loading => html!("p", {
                .class(styles::muted())
                .text("Загружаем состояние кампании…")
            }),
            SidebarView::Writing => writing::writing_panel(state, user),
            SidebarView::Voting => voting::voting_panel(state),
            SidebarView::Presentation => presentation::presentation_panel(state),
            SidebarView::Feed => html!("div", {
                .child(feed::greeting_feed(state, user))
                .child(cta::cta_panel(state, user))
            }),
        })
        .apply_if(includes_activity_feed(view), |builder| {
            builder.child(activity::activity_feed(state))
        })
        .child(html!("div", {
            .class(styles::note())
            .text_signal(state.note.signal_cloned())
        }))
        .child(html!("footer", {
            .text("С теплом и верой в маленькие чудеса ✨")
        }))
    })
}

#[cfg(test)]
mod sidebar_view_tests {
    use super::{includes_activity_feed, sidebar_view, SidebarView};
    use congratis_api_types::auth::Role;
    use congratis_api_types::greetings::GreetingsResponse;

    #[test]
    fn activity_feed_is_hidden_during_voting_and_presentation_only() {
        assert!(includes_activity_feed(SidebarView::Loading));
        assert!(includes_activity_feed(SidebarView::Writing));
        assert!(!includes_activity_feed(SidebarView::Voting));
        assert!(!includes_activity_feed(SidebarView::Presentation));
        assert!(includes_activity_feed(SidebarView::Feed));
    }

    #[test]
    fn participant_sidebar_has_one_view_for_each_projection_state() {
        assert_eq!(sidebar_view(Role::Participant, &None), SidebarView::Loading);
        assert_eq!(
            sidebar_view(
                Role::Participant,
                &Some(GreetingsResponse::Writing { items: Vec::new() })
            ),
            SidebarView::Writing
        );
        assert_eq!(
            sidebar_view(
                Role::Participant,
                &Some(GreetingsResponse::Voting { items: Vec::new() })
            ),
            SidebarView::Voting
        );
        assert_eq!(
            sidebar_view(
                Role::Participant,
                &Some(GreetingsResponse::Presentation { items: Vec::new() })
            ),
            SidebarView::Presentation
        );
        assert_eq!(sidebar_view(Role::Admin, &None), SidebarView::Loading);
        assert_eq!(
            sidebar_view(
                Role::Admin,
                &Some(GreetingsResponse::Writing { items: Vec::new() })
            ),
            SidebarView::Feed
        );
    }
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
