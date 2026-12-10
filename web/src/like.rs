//! Phase-aware like projection and shared interactive control.

use crate::data::spawn_toggle_like;
use crate::models::GreetingItemState;
use crate::prelude::*;
use crate::state::AppState;
use crate::styles;
use congratis_api_types::campaigns::CampaignPhase;
use futures_signals::signal::Signal;
use std::collections::HashSet;
use std::hash::Hash;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LikeView {
    Hidden,
    Interactive,
    CountOnly,
}

/// Phase owns visibility. Voting hearts remain visible for every other participant;
/// the local budget signal controls whether the button is enabled.
pub(crate) fn like_view(phase: Option<CampaignPhase>, own: bool) -> LikeView {
    match phase {
        Some(CampaignPhase::Writing) | None => LikeView::Hidden,
        Some(CampaignPhase::Voting) if !own => LikeView::Interactive,
        Some(CampaignPhase::Voting) => LikeView::Hidden,
        Some(CampaignPhase::Presentation) => LikeView::CountOnly,
    }
}

/// Лайкать можно только чужое поздравление и только в Voting.
pub(crate) fn can_toggle_like(phase: Option<CampaignPhase>, own: bool) -> bool {
    like_view(phase, own) == LikeView::Interactive
}

pub(crate) fn is_voting(phase: Option<CampaignPhase>) -> bool {
    phase == Some(CampaignPhase::Voting)
}

/// Pure gate for an already-visible Voting control.
pub(crate) fn like_allowed(
    liked: bool,
    used: usize,
    limit: usize,
    pending: bool,
    ended: bool,
) -> bool {
    !ended && !pending && (liked || used < limit)
}

/// RAII ownership of one in-flight key. Dropping the guard always releases both
/// the uniqueness key and the row-local signal observed by that row's control.
pub(crate) struct Pending<K: Eq + Hash> {
    keys: Mutable<HashSet<K>>,
    key: Option<K>,
    row_pending: Mutable<bool>,
}

impl<K: Eq + Hash + Clone> Pending<K> {
    pub(crate) fn acquire(
        keys: Mutable<HashSet<K>>,
        key: K,
        row_pending: Mutable<bool>,
    ) -> Option<Self> {
        if !keys.lock_mut().insert(key.clone()) {
            return None;
        }
        row_pending.set(true);
        Some(Self {
            keys,
            key: Some(key),
            row_pending,
        })
    }
}

impl<K: Eq + Hash> Drop for Pending<K> {
    fn drop(&mut self) {
        if let Some(key) = self.key.take() {
            self.keys.lock_mut().remove(&key);
            self.row_pending.set(false);
        }
    }
}

/// One collection-level FRP observer maintains the shared budget aggregate.
/// Every row contributes one liked signal; individual controls never rescan the collection.
pub(crate) fn watch_likes_used(state: &AppState) {
    let observer_state = state.clone();
    let used = state
        .greetings
        .signal_vec_cloned()
        .map_signal(|greeting| greeting.liked_by_me.signal())
        .to_signal_cloned()
        .map(|likes| likes.into_iter().filter(|liked| *liked).count());
    state.app_tasks.clone().spawn(used.for_each(move |used| {
        observer_state.likes_used.set_neq(used);
        async {}
    }));
}

/// Large inline SVG heart shared by the interactive and count-only projections.
pub(crate) fn heart_svg(filled: bool) -> Dom {
    svg!("svg", {
        .attr("viewBox", "0 0 24 24")
        .attr("width", "84")
        .attr("height", "84")
        // SVG sizing is expressed as a style attribute because Dominator's
        // SvgElement builder does not expose the HtmlElement .style() helper.
        .attr("style", "display:block;width:84px;height:84px;min-width:84px;min-height:84px;flex:none")
        .attr("aria-hidden", "true")
        .attr("focusable", "false")
        .child(svg!("path", {
            .attr("d", "M20.84 4.61a5.5 5.5 0 0 0-7.78 0L12 5.67l-1.06-1.06a5.5 5.5 0 0 0-7.78 7.78l1.06 1.06L12 21.23l7.78-7.78 1.06-1.06a5.5 5.5 0 0 0 0-7.78Z")
            .attr("fill", if filled { "#ff4058" } else { "none" })
            .attr("stroke", if filled { "#ff4058" } else { "currentColor" })
            .attr("stroke-width", "1.7")
            .attr("stroke-linecap", "round")
            .attr("stroke-linejoin", "round")
        }))
    })
}

/// A single phase projection shared by voting cards and the published feed.
pub(crate) fn like_slot(
    state: &AppState,
    greeting: &GreetingItemState,
) -> impl Signal<Item = Option<Dom>> + 'static {
    let phase = state
        .greetings_projection
        .signal_cloned()
        .map(|value| value.map(|value| value.phase()));
    let own = greeting.is_mine.clone();
    map_ref! {
        let phase = phase,
        let own = own.signal() => like_view(*phase, *own)
    }
    .dedupe()
    .map(clone!(state, greeting => move |view| match view {
        LikeView::Hidden => None,
        LikeView::CountOnly => Some(html!("div", {
            .class(styles::presentation_like_control())
            .attr_signal("aria-label", greeting.like_count.signal().map(|count| format!("Лайков: {count}")))
            .child(heart_svg(true))
            .child(html!("span", {
                .class(styles::presentation_like_count())
                .text_signal(greeting.like_count.signal().map(|count| count.to_string()))
            }))
        })),
        LikeView::Interactive => {
            let number = greeting.ornament_number;
            let liked = greeting.liked_by_me.clone();
            let pending = greeting.like_pending.clone();
            let allowed = map_ref! {
                let liked = liked.signal(),
                let used = state.likes_used.signal(),
                let total = state.greetings.signal_vec_cloned().len(),
                let pending = pending.signal(),
                let ended = state.session_ended_signal() =>
                    like_allowed(*liked, *used, congratis_domain::voting_like_limit(*total), *pending, *ended)
            };
            Some(html!("button", {
                .attr("type", "button")
                .attr("data-testid", "voting-like")
                .attr_signal("aria-label", greeting.liked_by_me.signal().map(|liked| if liked { "Убрать лайк" } else { "Поставить лайк" }))
                .attr_signal("aria-pressed", greeting.liked_by_me.signal().map(|liked| if liked { "true" } else { "false" }))
                .attr("title", "Нравится")
                .prop_signal("disabled", allowed.map(|allowed| !allowed))
                .class(styles::feed_like_button())
                .class_signal(styles::like_button_liked(), greeting.liked_by_me.signal())
                .child_signal(greeting.liked_by_me.signal().map(|liked| Some(html!("span", {
                    .class(styles::like_heart_stack())
                    .child(heart_svg(liked))
                }))))
                .child_signal(greeting.like_pending.signal().map(|pending| pending.then(|| html!("span", {
                    .class(styles::like_glow())
                    .attr("aria-hidden", "true")
                }))))
                .child_signal(greeting.like_celebration.signal().map(|celebrated| celebrated.then(|| html!("span", {
                    .class(styles::like_celebration())
                    .attr("aria-hidden", "true")
                    .child(html!("span", { .class(styles::like_trail_heart(0)).text("♥") }))
                    .child(html!("span", { .class(styles::like_trail_heart(1)).text("♥") }))
                    .child(html!("span", { .class(styles::like_trail_heart(2)).text("♥") }))
                    .child(html!("span", { .class(styles::like_trail_heart(3)).text("♥") }))
                }))))
                .event(clone!(state => move |_: events::Click| spawn_toggle_like(&state, number)))
            }))
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::{can_toggle_like, is_voting, like_allowed, like_view, LikeView};
    use crate::prelude::Mutable;
    use congratis_api_types::campaigns::CampaignPhase::{Presentation, Voting, Writing};

    #[test]
    fn own_greeting_can_never_be_liked() {
        assert!(can_toggle_like(Some(Voting), false));
        assert!(!can_toggle_like(Some(Voting), true));
        assert!(!can_toggle_like(Some(Writing), false));
        assert!(!can_toggle_like(Some(Presentation), false));
        assert!(!can_toggle_like(None, false));
    }

    #[test]
    fn like_view_is_owned_by_phase_and_can_like_only_narrows_voting() {
        assert_eq!(like_view(Some(Writing), false), LikeView::Hidden);
        assert_eq!(like_view(Some(Voting), false), LikeView::Interactive);
        assert_eq!(like_view(Some(Voting), true), LikeView::Hidden);
        assert_eq!(like_view(Some(Presentation), false), LikeView::CountOnly);
        assert_eq!(like_view(Some(Presentation), true), LikeView::CountOnly);
        assert_eq!(like_view(None, false), LikeView::Hidden);
    }

    #[test]
    fn like_allowed_respects_budget_pending_and_session_end() {
        assert!(like_allowed(false, 0, 1, false, false));
        assert!(like_allowed(true, 1, 1, false, false));
        assert!(!like_allowed(false, 1, 1, false, false));
        assert!(!like_allowed(false, 0, 1, true, false));
        assert!(!like_allowed(false, 0, 1, false, true));
    }

    #[test]
    fn mutations_are_rejected_outside_voting() {
        assert!(!is_voting(None));
        assert!(!is_voting(Some(Writing)));
        assert!(is_voting(Some(Voting)));
        assert!(!is_voting(Some(Presentation)));
    }

    #[test]
    fn pending_guard_releases_key_and_row_signal_on_drop() {
        let keys = Mutable::new(std::collections::HashSet::new());
        let row_pending = Mutable::new(false);
        {
            let _guard = super::Pending::acquire(keys.clone(), 7_i16, row_pending.clone())
                .expect("first request acquires the key");
            assert!(row_pending.get());
            assert!(keys.lock_ref().contains(&7));
            assert!(super::Pending::acquire(keys.clone(), 7_i16, row_pending.clone()).is_none());
        }
        assert!(!row_pending.get());
        assert!(!keys.lock_ref().contains(&7));
    }
}
