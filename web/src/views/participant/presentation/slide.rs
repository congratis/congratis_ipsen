//! Содержимое слайда: прогресс-сегменты, текст, лайк, финал.

use super::leaderboard::leaderboard;
use crate::data::toggle_greeting_like;
use crate::prelude::*;
use crate::state::AppState;
use crate::styles;
use crate::views::participant::own_ornament;
use futures_signals::signal::Signal;

pub(super) enum Slide<'a> {
    Greeting(&'a Greeting),
    Empty,
    Finale,
}

/// Что показывать на слайде `index`: поздравление, пустую ёлку или финал.
pub(super) fn slide_content(greetings: &[Greeting], index: usize) -> Slide<'_> {
    match greetings.get(index) {
        Some(greeting) => Slide::Greeting(greeting),
        None if greetings.is_empty() => Slide::Empty,
        None => Slide::Finale,
    }
}

impl Slide<'_> {
    /// (заголовок, текст, счётчик)
    fn texts(&self, index: usize, count: usize) -> (String, String, String) {
        match self {
            Slide::Greeting(g) => (
                g.display_name.clone(),
                g.message.clone(),
                format!("Поздравление {} из {}", index + 1, count),
            ),
            Slide::Empty => (
                "Ёлка ждёт добрых слов".into(),
                "Пока никто не добавил поздравление. Вернись сюда, когда появятся первые пожелания.".into(),
                "Пока пусто".into(),
            ),
            Slide::Finale => (
                "С Новым годом!".into(),
                "Спасибо, что поделились теплом и сделали этот год чуточку светлее.".into(),
                format!("Все {count} поздравлений просмотрены"),
            ),
        }
    }
}

pub(super) fn slide(state: &AppState, index: usize) -> Dom {
    let greetings = state.greetings.get_cloned();
    let count = greetings.len();
    let content = slide_content(&greetings, index);
    let author = match &content {
        Slide::Greeting(greeting) => Some(*greeting),
        _ => None,
    };
    let finale = matches!(content, Slide::Finale);
    let (title, message, counter) = content.texts(index, count);
    let paused = state.presentation.paused.clone();

    html!("div", {
        .class(styles::presentation_content(finale))
        .apply_if(finale, |b| b.attr("data-testid", "presentation-finale"))
        .child(html!("div", {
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
                        .style_signal("animation-play-state", paused.signal().map(|p| p.then_some("paused")))
                    }))
                })
            }))
        }))
        .child(html!("div", {.class(styles::kicker()).text("CONGRATIS · NEW YEAR PRESENTATION")}))
        .apply_if(author.is_some(), |b| b.child(greeting_author(author.unwrap())))
        .child(html!("h2", {.class(styles::presentation_title(finale)).attr("id", "presentation-title").attr("tabindex", "-1").attr("autofocus", "").text(&title)}))
        .child(html!("q", {
            .class(styles::presentation_message(finale))
            .apply_if(author.is_some(), |b| b.class(styles::presentation_quote()))
            .text(&message)
        }))
        .child(html!("div", {.class(styles::presentation_counter()).text(&counter)}))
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
        .prop_signal("disabled", ui.signal().map(|view| view.disabled))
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
        let [gone, back] = [None, Some(LikeView { liked: true, count: 3 })].map(like_ui);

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


#[cfg(test)]
mod like_slot_tests {
    use super::greeting_by_number;
    use congratis_api_types::greetings::Greeting;

    fn greeting(number: i16) -> Greeting {
        Greeting {
            ornament_number: number,
            display_name: format!("Participant {number}"),
            surname: String::new(),
            first_name: String::new(),
            avatar_url: None,
            message: format!("Greeting {number}"),
            like_count: 0,
            liked_by_me: false,
        }
    }

    #[test]
    fn like_target_follows_ornament_number_when_list_position_changes() {
        let mut items = vec![greeting(1), greeting(2)];
        assert_eq!(greeting_by_number(&items, 2).unwrap().message, "Greeting 2");

        items.insert(0, greeting(0));

        assert_eq!(greeting_by_number(&items, 2).unwrap().message, "Greeting 2");
    }
}
