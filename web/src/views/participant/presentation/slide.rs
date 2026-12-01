//! Содержимое слайда: прогресс-сегменты, текст, лайк, финал.

use super::leaderboard::leaderboard;
use crate::data::toggle_greeting_like;
use crate::prelude::*;
use crate::presentation::{is_paused, now, position, remaining, resolve, Cursor, SLIDE_MS};
use crate::state::AppState;
use crate::styles;
use crate::views::participant::own_ornament;

pub(super) enum Slide<'a> {
    Greeting(&'a Greeting),
    Empty,
    Finale,
}

/// Что показывать на слайде с заданной стабильной идентичностью.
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
pub(super) struct SlideKey {
    heading: String,
    message: String,
    author: Option<(i16, String, String, Option<String>)>,
}

/// Key excludes like fields so optimistic likes never rebuild slide content.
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

impl Slide<'_> {
    /// Заголовок и текст содержимого слайда.
    fn texts(&self) -> (String, String) {
        match self {
            Slide::Greeting(g) => (g.display_name.clone(), g.message.clone()),
            Slide::Empty => (
                "Ёлка ждёт добрых слов".into(),
                "Пока никто не добавил поздравление. Вернись сюда, когда появятся первые пожелания.".into(),
            ),
            Slide::Finale => (
                "С Новым годом!".into(),
                "Спасибо, что поделились теплом и сделали этот год чуточку светлее.".into(),
            ),
        }
    }
}

/// Позиция и размер прогресса вычисляются из текущего списка, а не снимка слайда.
fn progress_position(greetings: &[Greeting], cursor: Cursor) -> (usize, usize) {
    (
        position(greetings, resolve(greetings, cursor)),
        greetings.len(),
    )
}

fn counter_text(greetings: &[Greeting], cursor: Cursor) -> String {
    let (index, count) = progress_position(greetings, cursor);
    match slide_content(greetings, cursor) {
        Slide::Greeting(_) => format!("Поздравление {} из {}", index + 1, count),
        Slide::Empty => "Пока пусто".to_owned(),
        Slide::Finale => format!("Все {count} поздравлений просмотрены"),
    }
}

pub(super) fn slide(state: &AppState, cursor: Cursor) -> Dom {
    let greetings = state.greetings.get_cloned();
    let content = slide_content(&greetings, cursor);
    let author = match &content {
        Slide::Greeting(greeting) => Some(*greeting),
        _ => None,
    };
    let finale = matches!(content, Slide::Finale);
    let (title, message) = content.texts();

    html!("div", {
        .class(styles::presentation_content(finale))
        .apply_if(finale, |b| b.attr("data-testid", "presentation-finale"))
        .child_signal({
            let greetings = state.greetings.clone();
            let playback = state.presentation.playback.clone();
            map_ref! {
                let greetings = greetings.signal_cloned(),
                let playback = playback.signal() => progress_position(greetings, playback.cursor)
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
        .apply_if(author.is_some(), |b| b.child(greeting_author(author.unwrap())))
        .child(html!("h2", {.class(styles::presentation_title(finale)).attr("id", "presentation-title").attr("tabindex", "-1").attr("autofocus", "").text(&title)}))
        .child(html!("q", {
            .class(styles::presentation_message(finale))
            .apply_if(author.is_some(), |b| b.class(styles::presentation_quote()))
            .text(&message)
        }))
        .child(html!("div", {
            .class(styles::presentation_counter())
            .text_signal({
                let greetings = state.greetings.clone();
                let playback = state.presentation.playback.clone();
                map_ref! {
                    let greetings = greetings.signal_cloned(),
                    let playback = playback.signal() => counter_text(greetings, playback.cursor)
                }
                .dedupe_cloned()
            })
        }))
        .apply(|b| match author {
            Some(greeting) => b.child(like_slot(state, greeting.ornament_number)),
            None => b,
        })
        .apply_if(finale, |b| b.child(confetti()).child_signal(leaderboard(state)))
    })
}

/// Автор поздравления: фотография, если она есть, и спокойный текстовый fallback.
fn greeting_author(greeting: &Greeting) -> Dom {
    let initial = greeting
        .display_name
        .chars()
        .next()
        .unwrap_or('✦')
        .to_uppercase()
        .to_string();

    html!("div", {
        .class(styles::presentation_author())
        .child(if let Some(url) = greeting.avatar_url.as_deref() {
            html!("img", {
                .class(styles::presentation_avatar())
                .attr("src", url)
                .attr("alt", "")
                .attr("aria-hidden", "true")
            })
        } else {
            html!("div", {
                .class(styles::presentation_avatar_fallback())
                .attr("aria-hidden", "true")
                .text(&initial)
            })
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
            ornament_number: number,
            display_name: format!("Guest {number}"),
            surname: String::new(),
            first_name: String::new(),
            avatar_url: None,
            message: format!("Message {number}"),
            like_count: 0,
            liked_by_me: false,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LikeView {
    liked: bool,
    count: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LikeUi {
    disabled: bool,
    pressed: bool,
    count: Option<usize>,
}

/// Извлекает состояние лайка по стабильному номеру поздравления.
fn like_view_of(items: &[Greeting], number: i16) -> Option<LikeView> {
    items
        .iter()
        .find(|greeting| greeting.ornament_number == number)
        .map(|greeting| LikeView {
            liked: greeting.liked_by_me,
            count: greeting.like_count,
        })
}

/// Преобразует состояние данных в полное состояние кнопки.
fn like_ui(view: Option<LikeView>) -> LikeUi {
    match view {
        Some(view) => LikeUi {
            disabled: false,
            pressed: view.liked,
            count: Some(view.count),
        },
        None => LikeUi {
            disabled: true,
            pressed: false,
            count: None,
        },
    }
}

/// Лайк под слайдом (или пометка «Это твоё поздравление»).
fn like_slot(state: &AppState, number: i16) -> Dom {
    let own = state.user.lock_ref().as_ref().and_then(own_ornament) == Some(number);
    if own {
        html!("p", {
            .class(styles::muted())
            .text("Это твоё поздравление")
        })
    } else {
        like_button(state, number)
    }
}

/// Кнопка создаётся один раз; её состояние обновляется реактивно без замены DOM-узла.
fn like_button(state: &AppState, number: i16) -> Dom {
    let ui = state
        .greetings
        .signal_ref(move |items| like_view_of(items, number))
        .map(like_ui)
        .dedupe()
        .broadcast();

    let pressed = || ui.signal().map(|view| view.pressed);

    html!("button", {
        .class_signal(styles::presentation_like(false), pressed().map(|liked| !liked))
        .class_signal(styles::presentation_like(true), pressed())
        .prop_signal("disabled", map_ref! {
            let view = ui.signal(),
            let pending = state.pending_likes.signal_cloned() => view.disabled || pending.contains(&number)
        })
        .attr_signal("aria-pressed", pressed().map(|liked| Some(if liked { "true" } else { "false" })))
        .attr("data-testid", "presentation-like")
        .attr("type", "button")
        .attr("aria-label", "Нравится")
        .attr("title", "Поставить или убрать лайк")
        .child(html!("span", {
            .class(styles::presentation_like_heart())
            .attr("data-testid", "presentation-like-heart")
            .attr("aria-hidden", "true")
            .text_signal(pressed().map(|liked| if liked { "♥" } else { "♡" }))
        }))
        .child(html!("span", {
            .text_signal(ui.signal().map(|view| {
                view.count.map(|count| count.to_string()).unwrap_or_default()
            }))
        }))
        .event(clone!(state => move |_: events::Click| {
            let state = state.clone();
            spawn_local(async move { toggle_greeting_like(state, number).await; });
        }))
    })
}

#[cfg(test)]
mod like_tests {
    use super::{like_ui, like_view_of, LikeUi, LikeView};
    use congratis_api_types::greetings::Greeting;

    fn greeting(number: i16, liked: bool, count: usize) -> Greeting {
        Greeting {
            ornament_number: number,
            display_name: "x".into(),
            surname: String::new(),
            first_name: String::new(),
            avatar_url: None,
            message: "m".into(),
            like_count: count,
            liked_by_me: liked,
        }
    }

    #[test]
    fn view_follows_ornament_number_not_position() {
        let mut list = vec![greeting(1, false, 0), greeting(2, true, 5)];
        let expected = Some(LikeView {
            liked: true,
            count: 5,
        });
        assert_eq!(like_view_of(&list, 2), expected);

        list.insert(0, greeting(0, false, 9));

        assert_eq!(like_view_of(&list, 2), expected);
    }

    #[test]
    fn missing_record_disables_button_and_clears_count() {
        assert_eq!(
            like_ui(None),
            LikeUi {
                disabled: true,
                pressed: false,
                count: None,
            }
        );
    }

    #[test]
    fn restored_record_enables_button_with_actual_state() {
        let [gone, back] = [
            None,
            Some(LikeView {
                liked: true,
                count: 3,
            }),
        ]
        .map(like_ui);

        assert!(gone.disabled);
        assert_eq!(
            back,
            LikeUi {
                disabled: false,
                pressed: true,
                count: Some(3),
            }
        );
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
