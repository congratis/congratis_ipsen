//! Содержимое слайда: прогресс-сегменты, текст, лайк, финал.

use super::leaderboard::leaderboard;
use crate::models::GreetingItemState;
use crate::prelude::*;
use crate::presentation::{
    is_paused, now, position_numbers, remaining, resolve_numbers, Cursor, SLIDE_MS,
};
#[cfg(test)]
use crate::presentation::{position, resolve};
use crate::state::AppState;
use crate::styles;

#[cfg(test)]
pub(super) enum Slide<'a> {
    Greeting(&'a Greeting),
    Empty,
    Finale,
}

/// Что показывать на слайде с заданной стабильной идентичностью.
#[cfg(test)]
pub(super) fn slide_content(greetings: &[Greeting], cursor: Cursor) -> Slide<'_> {
    let cursor = resolve(greetings, cursor);

    match cursor {
        Cursor::Greeting(number) => greetings
            .iter()
            .find(|greeting| greeting.ornament_number == number)
            .map(Slide::Greeting)
            .unwrap_or(Slide::Finale),
        Cursor::End if greetings.is_empty() => Slide::Empty,
        Cursor::End => Slide::Finale,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg(test)]
pub(super) struct SlideKey {
    heading: String,
    message: String,
    author: Option<(i16, String, String, Option<String>)>,
}

/// Key excludes like fields so optimistic likes never rebuild slide content.
#[cfg(test)]
pub(super) fn slide_key(greetings: &[Greeting], cursor: Cursor) -> SlideKey {
    match slide_content(greetings, cursor) {
        Slide::Greeting(greeting) => SlideKey {
            heading: greeting.display_name.clone(),
            message: greeting.message.clone(),
            author: Some((
                greeting.ornament_number,
                greeting.first_name.clone(),
                greeting.surname.clone(),
                greeting.avatar_url.clone(),
            )),
        },
        Slide::Empty => SlideKey {
            heading: "Ёлка ждёт добрых слов".into(),
            message:
                "Пока никто не добавил поздравление. Вернись сюда, когда появятся первые пожелания."
                    .into(),
            author: None,
        },
        Slide::Finale => SlideKey {
            heading: "С Новым годом!".into(),
            message: "Спасибо, что поделились теплом и сделали этот год чуточку светлее.".into(),
            author: None,
        },
    }
}

/// Позиция и размер прогресса вычисляются из текущего списка, а не снимка слайда.
#[cfg(test)]
fn progress_position(greetings: &[Greeting], cursor: Cursor) -> (usize, usize) {
    (
        position(greetings, resolve(greetings, cursor)),
        greetings.len(),
    )
}

#[cfg(test)]
fn counter_text(greetings: &[Greeting], cursor: Cursor) -> String {
    let (index, count) = progress_position(greetings, cursor);
    match slide_content(greetings, cursor) {
        Slide::Greeting(_) => format!("Поздравление {} из {}", index + 1, count),
        Slide::Empty => "Пока пусто".to_owned(),
        Slide::Finale => format!("Все {count} поздравлений просмотрены"),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SlideKind {
    Greeting(i16),
    Empty,
    Finale,
}

fn slide_kind(numbers: &[i16], cursor: Cursor) -> SlideKind {
    match resolve_numbers(numbers, cursor) {
        Cursor::Greeting(number) => SlideKind::Greeting(number),
        Cursor::End if numbers.is_empty() => SlideKind::Empty,
        Cursor::End => SlideKind::Finale,
    }
}

/// Identity used by the presentation host: visible text is bound to item signals,
/// so only the resolved greeting and list size participate in host reconciliation.
pub(super) fn slide_identity_key(numbers: &[i16], cursor: Cursor) -> (SlideKind, usize) {
    (slide_kind(numbers, cursor), numbers.len())
}

fn progress_position_numbers(numbers: &[i16], cursor: Cursor) -> (usize, usize) {
    (
        position_numbers(numbers, resolve_numbers(numbers, cursor)),
        numbers.len(),
    )
}

fn counter_text_numbers(numbers: &[i16], cursor: Cursor) -> String {
    let (index, count) = progress_position_numbers(numbers, cursor);
    match slide_kind(numbers, cursor) {
        SlideKind::Greeting(_) => format!("Поздравление {} из {}", index + 1, count),
        SlideKind::Empty => "Пока пусто".to_owned(),
        SlideKind::Finale => format!("Все {count} поздравлений просмотрены"),
    }
}

/// `identity_kind` приходит из ключа хоста (`slide_identity_key`): при смене вида слайда
/// хост пересоздаёт слайд, поэтому `finale` здесь не нужно пересчитывать из состояния.
pub(super) fn slide(state: &AppState, cursor: Cursor, identity_kind: SlideKind) -> Dom {
    // Lifecycle callbacks outlive this function, so capture an owned application state.
    let state = state.clone();
    let focus_heading_after_insert = state.presentation.focus_heading_after_insert.clone();
    let heading_focused = state.presentation.heading_focused.clone();
    let finale = identity_kind == SlideKind::Finale;

    html!("div", {
        .class(styles::presentation_content(finale))
        .apply_if(finale, |b| b.attr("data-testid", "presentation-finale"))
        .child_signal({
            let greetings = state.greetings.clone();
            let playback = state.presentation.playback.clone();
            map_ref! {
                let numbers = greetings.signal_vec_cloned().to_signal_cloned()
                    .map(|items| items.into_iter().map(|item| item.ornament_number).collect::<Vec<_>>()),
                let playback = playback.signal() => progress_position_numbers(numbers, playback.cursor)
            }
            .dedupe()
            .map(clone!(playback => move |(index, count)| {
                Some(html!("div", {
                    .class(styles::presentation_progress())
                    .attr("aria-label", "Прогресс презентации")
                    .children((0..count).map(|segment| {
                        html!("div", {
                            .class(styles::progress_segment())
                            .child(html!("span", {
                                .class(styles::progress_fill())
                                .attr("data-testid", "presentation-progress-fill")
                                .apply_if(segment == index, |b| b.class(styles::progress_fill_running()))
                                .apply_if(segment < index, |b| b.style("width", "100%"))
                                .style_signal("animation-play-state", playback.signal().map(|value| is_paused(value.clock).then_some("paused")))
                                .style_signal("animation-delay", playback.signal().map(|value| {
                                    format!("-{}ms", SLIDE_MS.saturating_sub(remaining(value.clock, now())))
                                }))
                            }))
                        })
                    }))
                }))
            }))
        })
        .child(html!("div", {.class(styles::kicker()).text("CONGRATIS · NEW YEAR PRESENTATION")}))
        .child_signal(state.greetings.signal_vec_cloned().to_signal_cloned().map(move |items| {
            let numbers = items.iter().map(|item| item.ornament_number).collect::<Vec<_>>();
            match slide_kind(&numbers, cursor) {
                SlideKind::Greeting(number) => items.into_iter()
                    .find(|item| item.ornament_number == number)
                    .map(|item| greeting_author(&item)),
                SlideKind::Empty | SlideKind::Finale => None,
            }
        }))
        .child_signal(state.greetings.signal_vec_cloned().to_signal_cloned().map(move |items| {
            let numbers = items.iter().map(|item| item.ornament_number).collect::<Vec<_>>();
            match slide_kind(&numbers, cursor) {
                SlideKind::Greeting(number) => items.into_iter()
                    .find(|item| item.ornament_number == number)
                    .map(|item| html!("h2", {
                        .class(styles::presentation_title(finale))
                        .attr("id", "presentation-title")
                        .attr("tabindex", "-1")
                        .attr("autofocus", "")
                        .event(clone!(heading_focused => move |_: events::FocusIn| heading_focused.set(true)))
                        .event(clone!(heading_focused => move |_: events::FocusOut| heading_focused.set(false)))
                        .after_inserted(clone!(focus_heading_after_insert => move |element| {
                            if focus_heading_after_insert.get() {
                                focus_heading_after_insert.set(false);
                                let _ = element.focus();
                            }
                        }))
                        .text_signal(item.display_name.signal_cloned())
                    })),
                SlideKind::Empty => Some(html!("h2", {
                    .class(styles::presentation_title(finale))
                    .attr("id", "presentation-title")
                    .attr("tabindex", "-1")
                    .attr("autofocus", "")
                    .event(clone!(heading_focused => move |_: events::FocusIn| heading_focused.set(true)))
                    .event(clone!(heading_focused => move |_: events::FocusOut| heading_focused.set(false)))
                    .after_inserted(clone!(focus_heading_after_insert => move |element| {
                        if focus_heading_after_insert.get() {
                            focus_heading_after_insert.set(false);
                            let _ = element.focus();
                        }
                    }))
                    .text("Ёлка ждёт добрых слов")
                })),
                SlideKind::Finale => Some(html!("h2", {
                    .class(styles::presentation_title(finale))
                    .attr("id", "presentation-title")
                    .attr("tabindex", "-1")
                    .attr("autofocus", "")
                    .after_inserted(clone!(focus_heading_after_insert => move |element| {
                        if focus_heading_after_insert.get() {
                            focus_heading_after_insert.set(false);
                            let _ = element.focus();
                        }
                    }))
                    .text("С Новым годом!")
                })),
            }
        }))
        .child_signal(state.greetings.signal_vec_cloned().to_signal_cloned().map(move |items| {
            let numbers = items.iter().map(|item| item.ornament_number).collect::<Vec<_>>();
            match slide_kind(&numbers, cursor) {
                SlideKind::Greeting(number) => items.into_iter()
                    .find(|item| item.ornament_number == number)
                    .map(|item| html!("q", {
                        .class(styles::presentation_message(finale))
                        .class(styles::presentation_quote())
                        .text_signal(item.message.signal_cloned())
                    })),
                SlideKind::Empty => Some(html!("q", {
                    .class(styles::presentation_message(finale))
                    .text("Пока никто не добавил поздравление. Вернись сюда, когда появятся первые пожелания.")
                })),
                SlideKind::Finale => Some(html!("q", {
                    .class(styles::presentation_message(finale))
                    .text("Спасибо, что поделились теплом и сделали этот год чуточку светлее.")
                })),
            }
        }))
        .child(html!("div", {
            .class(styles::presentation_counter())
            .text_signal({
                let greetings = state.greetings.clone();
                let playback = state.presentation.playback.clone();
                map_ref! {
                    let numbers = greetings.signal_vec_cloned().to_signal_cloned()
                        .map(|items| items.into_iter().map(|item| item.ornament_number).collect::<Vec<_>>()),
                    let playback = playback.signal() => counter_text_numbers(numbers, playback.cursor)
                }
                .dedupe_cloned()
            })
        }))
        // The slide host key intentionally excludes likes; this child subscribes
        // directly to the selected row's count and never rebuilds the slide.
        .child_signal(state.greetings.signal_vec_cloned().to_signal_cloned().map(move |items| {
            let numbers = items.iter().map(|item| item.ornament_number).collect::<Vec<_>>();
            match slide_kind(&numbers, cursor) {
                SlideKind::Greeting(number) => items.into_iter()
                    .find(|item| item.ornament_number == number)
                    .map(|item| html!("div", {
                        .class(styles::presentation_like_control())
                        .attr_signal("aria-label", item.like_count.signal().map(|count| format!("Лайков: {count}")))
                        .child(crate::like::heart_svg(true))
                        .child(html!("span", {
                            .class(styles::presentation_like_count())
                            .text_signal(item.like_count.signal().map(|count| count.to_string()))
                        }))
                    })),
                SlideKind::Empty | SlideKind::Finale => None,
            }
        }))
        .apply_if(finale, |b| b.child(confetti()).child_signal(leaderboard(&state)))
    })
}

/// Автор поздравления: фотография, если она есть, и спокойный текстовый fallback.
fn greeting_author(greeting: &GreetingItemState) -> Dom {
    html!("div", {
        .class(styles::presentation_author())
        .child_signal(map_ref! {
            let avatar = greeting.avatar_url.signal_cloned(),
            let name = greeting.display_name.signal_cloned() => {
                if let Some(url) = avatar.as_deref() {
                    Some(html!("img", {
                        .class(styles::presentation_avatar())
                        .attr("src", url)
                        .attr("alt", "")
                        .attr("aria-hidden", "true")
                    }))
                } else {
                    let initial = name.chars().next().unwrap_or('✦').to_uppercase().to_string();
                    Some(html!("div", {
                        .class(styles::presentation_avatar_fallback())
                        .attr("aria-hidden", "true")
                        .text(&initial)
                    }))
                }
            }
        })
    })
}

#[cfg(test)]
mod slide_content_tests {
    use super::{slide_content, Slide};
    use crate::presentation::Cursor;
    use congratis_api_types::greetings::Greeting;

    fn greeting(number: i16) -> Greeting {
        Greeting {
            id: format!("test-greeting-{number}"),
            ornament_number: number,
            display_name: format!("Guest {number}"),
            surname: String::new(),
            first_name: String::new(),
            avatar_url: None,
            message: format!("Message {number}"),
            like_count: 0,
            liked_by_me: false,
            is_mine: false,
            can_like: false,
        }
    }

    #[test]
    fn slide_content_uses_ornament_identity_after_insertions() {
        let greetings = [greeting(2), greeting(4), greeting(6)];
        match slide_content(&greetings, Cursor::Greeting(4)) {
            Slide::Greeting(greeting) => assert_eq!(greeting.ornament_number, 4),
            _ => panic!("expected the greeting identified by ornament number"),
        }
    }

    #[test]
    fn missing_cursor_resolves_to_nearest_greater_greeting_or_finale() {
        let greetings = [greeting(2), greeting(6)];
        match slide_content(&greetings, Cursor::Greeting(4)) {
            Slide::Greeting(greeting) => assert_eq!(greeting.ornament_number, 6),
            _ => panic!("expected the nearest greater greeting"),
        }
        assert!(matches!(
            slide_content(&greetings, Cursor::Greeting(7)),
            Slide::Finale
        ));
    }

    #[test]
    fn slide_key_ignores_like_updates_but_tracks_visible_content() {
        use super::slide_key;

        let mut item = greeting(2);
        let before = slide_key(&[item.clone()], Cursor::Greeting(2));
        item.liked_by_me = true;
        item.like_count = 1;
        assert_eq!(slide_key(&[item.clone()], Cursor::Greeting(2)), before);

        item.message.push_str(" updated");
        assert_ne!(slide_key(&[item.clone()], Cursor::Greeting(2)), before);
        assert_ne!(slide_key(&[greeting(6)], Cursor::Greeting(2)), before);
    }

    #[test]
    fn progress_and_counter_recompute_after_list_changes() {
        use super::{counter_text, progress_position};

        let cursor = Cursor::Greeting(4);
        let initial = [greeting(2), greeting(4), greeting(6)];
        assert_eq!(progress_position(&initial, cursor), (1, 3));
        assert_eq!(counter_text(&initial, cursor), "Поздравление 2 из 3");

        let inserted = [greeting(1), greeting(2), greeting(4), greeting(6)];
        assert_eq!(progress_position(&inserted, cursor), (2, 4));
        assert_eq!(counter_text(&inserted, cursor), "Поздравление 3 из 4");

        let removed = [greeting(1), greeting(2), greeting(6)];
        assert_eq!(progress_position(&removed, cursor), (2, 3));
        assert_eq!(counter_text(&removed, cursor), "Поздравление 3 из 3");
    }

    #[test]
    fn end_and_empty_list_have_distinct_content() {
        let greetings = [greeting(2)];
        assert!(matches!(
            slide_content(&greetings, Cursor::End),
            Slide::Finale
        ));
        let empty: [Greeting; 0] = [];
        assert!(matches!(slide_content(&empty, Cursor::End), Slide::Empty));
    }
}

fn confetti() -> Dom {
    const COLORS: [&str; 5] = ["#e8c77b", "#e5546b", "#fff5dc", "#76b99a", "#c69a4c"];
    html!("div", {
        .class(styles::presentation_confetti())
        .attr("aria-hidden", "true")
        .children((0..24).map(|index| {
            let left = (index * 37 + 11) % 100;
            let delay = -(((index * 13) % 30) as i32);
            let color = COLORS[index % COLORS.len()];
            html!("span", {
                .class(styles::presentation_confetti_piece())
                .style("left", &format!("{left}%"))
                .style("background", color)
                .style("animation-delay", &format!("{delay}ms"))
                .style("transform", &format!("rotate({}deg)", (index * 29) % 180))
            })
        }))
    })
}
