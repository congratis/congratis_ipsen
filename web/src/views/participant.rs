//! Экран участника (ёлка, лента, лидерборд).

use crate::api::post_empty;
use crate::data::toggle_greeting_like;
use crate::dialog::{remember_dialog_trigger, restore_dialog_focus, schedule_dialog_focus};
use crate::presentation::{
    exit_presentation, play_presentation_audio, set_music_volume, set_presentation_index,
    start_presentation, toggle_music_mute, toggle_presentation_pause,
};
use crate::session::reset_session_state;
use crate::state::AppState;
use crate::util::set_note;
use crate::views::components::{avatar_dom, ipsen_brand};
use crate::views::ornaments::ornament_positions;
use crate::views::submission_form::show_form;
use crate::prelude::*;

pub(crate) fn participant_tree(state: AppState, user: User) -> Dom {
    let is_mine = user.role == "participant";
    let pill_label = if is_mine {
        format!("Твой шар №{}", user.subject_id)
    } else {
        "Режим администратора".to_string()
    };
    html!("main", {
        .class("shell")
        .class_signal("authenticated-shell", futures_signals::signal::always(is_mine))
        .child_signal(futures_signals::signal::always(is_mine).map(|visible| visible.then(ipsen_brand)))
        .child(html!("div", {.class("eyebrow").text("A LITTLE CHRISTMAS MAGIC")}))
        .child(html!("h1", {.text("Ёлка добрых ").child(html!("span", {.text("пожеланий")}))}))
        .child(html!("p", {.class("team-subtitle").text_signal(state.campaign_title.signal_cloned())}))
        .child(html!("p", {.class("lead").text("Выбери шар — внутри тебя ждёт новогоднее поздравление. Все пожелания команды собраны на одной ёлке.")}))
        .child(html!("div", {
            .class("toolbar")
             .child(html!("span", {
                .class("pill")
                .text(&pill_label)
            }))
            .child(html!("span", {
                .class("pill")
                .class("online-count")
                .attr("aria-label", "Участников онлайн")
                .text_signal(state.online_count.signal().map(|count| format!("● {count} онлайн")))
            }))
            .child_signal(futures_signals::signal::always(!is_mine).map(|visible| {
                visible.then(|| html!("button", {
                    .class("secondary")
                    .text("Админка")
                    .event(|_: events::Click| routing::go_to_url("/#/admin"))
                }))
            }))
            .child(html!("button", {
                .class("secondary")
                .text("Выйти")
                .event(clone!(state => move |_: events::Click| {
                    let csrf = state.csrf();
                    let s = state.clone();
                    spawn_local(async move {
                        match post_empty("/api/auth/logout", &csrf).await {
                            Ok(()) => {
                                reset_session_state(&s);
                                routing::go_to_url("/");
                            }
                            Err(error) => set_note(&s, error),
                        }
                    });
                }))
            }))
        }))
        .child(html!("div", {.class("tree-frame")
            .child(html!("img", {.class("tree-art").attr("src","/christmas-tree.webp").attr("alt","Иллюстрированная новогодняя ёлка")}))
            .child_signal(state.greetings.signal_cloned().map(clone!(state => move |greeting_snapshot| {
                let points = ornament_positions(state.campaign_count.get());
                Some(html!("div", {.class("hotspots").children(points.iter().enumerate().map(|(index,(x,y))| {
                    let number=(index+1) as i16;
                    let greeting=greeting_snapshot.iter().find(|g|g.ornament_number==number).cloned();
                    let mine=is_mine && user.subject_id.parse::<i16>().ok()==Some(number);
                    html!("button", {
                        .class("ornament")
                        .class_signal("dense", futures_signals::signal::always(points.len() > 20))
                        .class_signal("filled", futures_signals::signal::always(greeting.is_some()))
                        .class_signal("mine", futures_signals::signal::always(mine))
                        .class_signal("presenting", state.presentation_ornament.signal_cloned().map(move |selected| selected == Some(number)))
                        .style("left", &format!("{x}%")).style("top",&format!("{y}%"))
                        .attr("aria-label",&format!("Шар номер {number}"))
                        .text(&number.to_string())
                        .event(clone!(state, greeting => move |event: events::Click| {
                            if let Some(g)=greeting.clone() {
                                remember_dialog_trigger(&state, &event);
                                state.selected.set(Some(g));
                                schedule_dialog_focus("greeting-dialog");
                            }
                            else if mine {
                                remember_dialog_trigger(&state, &event);
                                show_form(state.clone());
                            }
                            else { set_note(&state, "Этот шар пока свободен"); }
                        }))
                    })
                }))}))
            })))
            .child_signal(state.campaign_count.signal().map(clone!(state => move |participant_count| {
                Some(html!("div", {
                    .class("tree-progress")
                    .child_signal({
                        let progress_state = state.clone();
                        state.submitted_count.signal().map(move |submitted_count| {
                        let button_state = progress_state.clone();
                        let safe_submitted = submitted_count.min(participant_count);
                        let percent = if participant_count == 0 { 0.0 } else {
                            safe_submitted as f64 / participant_count as f64 * 100.0
                        };
                        Some(html!("div", {
                            .class("progress-content")
                            .child(html!("div", {
                                .class("candy-track")
                                .attr("role", "progressbar")
                                .attr("aria-label", "Опубликованные поздравления")
                                .attr("aria-valuemin", "0")
                                .attr("aria-valuemax", &participant_count.to_string())
                                .attr("aria-valuenow", &safe_submitted.to_string())
                                .child(html!("div", {
                                    .class("candy-fill")
                                    .style("width", &format!("{percent:.2}%"))
                                }))
                            }))
                            .child(html!("span", {
                                .class("progress-count")
                                .text(&format!("{safe_submitted} / {participant_count}"))
                            }))
                            .child(html!("button", {
                                .class("presentation-launch")
                                .attr("type", "button")
                                .text("▶ Play")
                                 .event(clone!(button_state => move |event: events::Click| {
                                    remember_dialog_trigger(&button_state, &event);
                                    start_presentation(button_state.clone());
                                    schedule_dialog_focus("presentation-dialog");
                                }))
                            }))
                        }))
                    })
                    })
                }))
            })))
        }))
        .child(html!("div", {.class("legend")
            .child(html!("span", {.child(html!("i", {.class("dot")})).text("Свободный шар")}))
            .child(html!("span", {.child(html!("i", {.class("dot").class("filled")})).text("Опубликованное поздравление")}))
        }))
        .child(html!("div", {.class("note").text_signal(state.note.signal_cloned())}))
        .child(html!("footer", {.text("С теплом и верой в маленькие чудеса ✨")}))
        .child_signal(state.selected.signal_cloned().map(clone!(state => move |selected| {
            selected.map(|greeting| {
                let ordered = state.greetings.get_cloned();
                let current_index = ordered.iter().position(|item| item.ornament_number == greeting.ornament_number);
                let previous = current_index.and_then(|index| index.checked_sub(1)).and_then(|index| ordered.get(index)).cloned();
                let next = current_index.and_then(|index| ordered.get(index + 1)).cloned();
                let counter = current_index.map(|index| format!("Поздравление {} из {}", index + 1, ordered.len())).unwrap_or_default();
                html!("dialog", {
                    .class("overlay")
                    .attr("id", "greeting-dialog")
                    .attr("aria-labelledby", "greeting-title")
                    .child(html!("section", {
                        .class("dialog")

                        .child(html!("button", {
                            .class("close")
                            .attr("type", "button")
                            .attr("aria-label", "Закрыть поздравление")
                            .attr("autofocus", "")
                            .text("×")
                                                        .event(clone!(state => move |_: events::Click| {
                                state.selected.set(None);
                                restore_dialog_focus(&state);
                            }))
                        }))
                        .child(html!("div", {
                            .class("kicker")
                            .text("CHRISTMAS WISH")
                        }))
                        .child(avatar_dom(&greeting.surname, &greeting.first_name, greeting.avatar_url.clone()))
                        .child(html!("h2", {
                            .attr("id", "greeting-title")
                            .text(&format!("С теплом, {}", greeting.display_name))
                        }))
                        .child(html!("p", {
                            .class("greeting-message")
                            .text(&greeting.message)
                        }))
                        .child(html!("div", {
                            .class("greeting-navigation")
                            .child(match previous.clone() {
                                Some(item) => html!("button", {
                                    .class("secondary")
                                    .attr("type", "button")
                                    .attr("aria-label", "Предыдущее поздравление")
                                    .text("← Назад")
                                    .event(clone!(state => move |_: events::Click| {
                                        state.selected.set(Some(item.clone()));
                                        schedule_dialog_focus("greeting-dialog");
                                    }))
                                }),
                                None => html!("button", {
                                    .class("secondary")
                                    .attr("type", "button")
                                    .attr("disabled", "")
                                    .attr("aria-label", "Предыдущее поздравление")
                                    .text("← Назад")
                                })
                            })
                            .child(html!("span", {
                                .class("greeting-counter")
                                .text(&counter)
                            }))
                            .child(match next.clone() {
                                Some(item) => html!("button", {
                                    .class("secondary")
                                    .attr("type", "button")
                                    .attr("aria-label", "Следующее поздравление")
                                    .text("Вперёд →")
                                    .event(clone!(state => move |_: events::Click| state.selected.set(Some(item.clone()))))
                                }),
                                None => html!("button", {
                                    .class("secondary")
                                    .attr("type", "button")
                                    .attr("disabled", "")
                                    .attr("aria-label", "Следующее поздравление")
                                    .text("Вперёд →")
                                })
                            })
                        }))
                        .child(html!("button", {
                            .class("primary")
                            .attr("type", "button")
                            .text("Вернуться к ёлке")
                                                        .event(clone!(state => move |_: events::Click| {
                                state.selected.set(None);
                                restore_dialog_focus(&state);
                            }))
                        }))
                    }))
                })
            })
        })))
        .child_signal(state.presentation.signal().map(clone!(state => move |active| {
            if !active {
                None
            } else {
                Some(html!("dialog", {
                    .class("presentation-overlay")
                    .attr("id", "presentation-dialog")
                    .attr("aria-labelledby", "presentation-title")
                    .child(html!("section", {
                        .class("presentation-card")
                        .child(html!("button", {
                            .class("presentation-tap-zone")
                            .class("presentation-tap-prev")
                            .attr("type", "button")
                            .attr("aria-label", "Предыдущее поздравление")
                            .event(clone!(state => move |_: events::Click| {
                                let current = state.presentation_index.get();
                                if current > 0 { set_presentation_index(&state, current - 1); }
                            }))
                        }))
                        .child(html!("button", {
                            .class("presentation-tap-zone")
                            .class("presentation-tap-next")
                            .attr("type", "button")
                            .attr("aria-label", "Следующее поздравление")
                            .event(clone!(state => move |_: events::Click| {
                                let current = state.presentation_index.get();
                                let total = state.greetings.lock_ref().len();
                                if current < total { set_presentation_index(&state, current + 1); }
                            }))
                        }))
                        .child_signal(state.presentation_index.signal().map(clone!(state => move |index| {
                            let greetings = state.greetings.get_cloned();
                            let count = greetings.len();
                            let current = greetings.get(index).cloned();
                            let (title, message, counter) = if let Some(greeting) = current {
                                (
                                    format!("С теплом, {}", greeting.display_name),
                                    greeting.message,
                                    format!("Поздравление {} из {}", index + 1, count)
                                )
                            } else if count == 0 {
                                (
                                    "Ёлка ждёт добрых слов".to_string(),
                                    "Пока никто не добавил поздравление. Вернись сюда, когда появятся первые пожелания.".to_string(),
                                    "Пока пусто".to_string()
                                )
                            } else {
                                (
                                    "С Новым годом!".to_string(),
                                    "Спасибо, что поделились теплом и сделали этот год чуточку светлее.".to_string(),
                                    format!("Все {} поздравлений просмотрены", count)
                                )
                            };
                            let finale = Mutable::new(index == count && count > 0);
                            Some(html!("div", {
                                .class("presentation-content")
                                .class_signal("presentation-finale", finale.signal())
                                .child(html!("div", {
                                    .class("presentation-progress")
                                    .attr("aria-label", "Прогресс презентации")
                                    .children((0..count).map(|segment| {
                                        html!("div", {
                                            .class("presentation-progress-segment")
                                            .child(html!("span", {
                                                .class("presentation-progress-fill")
                                                .class_signal("running", futures_signals::signal::always(segment == index && index < count))
                                                .class_signal("is-paused", state.presentation_paused.signal())
                                                .style("width", if segment < index { "100%" } else { "0%" })
                                            }))
                                        })
                                    }))
                                }))
                                .child(html!("div", {.class("kicker").text("CONGRATIS · NEW YEAR PRESENTATION")}))
                                .child(html!("h2", {
                                    .attr("id", "presentation-title")
                                    .text(&title)
                                }))
                                .child(html!("p", {
                                    .class("presentation-message")
                                    .text(&message)
                                }))
                                .child(html!("div", {
                                    .class("presentation-counter")
                                    .text(&counter)
                                }))
                                .child_signal(state.greetings.signal_cloned().map(clone!(state => move |items| {
                                    if let Some(greeting) = items.get(index).cloned() {
                                        let number = greeting.ornament_number;
                                        let own = state.user.lock_ref().as_ref().is_some_and(|user| user.role == "participant" && user.subject_id.parse::<i16>().ok() == Some(number));
                                        if own { return Some(html!("p", {.class("muted").text("Это твоё поздравление")})); }
                                        Some(html!("button", {
                                            .class("presentation-like")
                                            .class_signal("liked", state.greetings.signal_cloned().map(move |list| list.iter().find(|item| item.ornament_number == number).is_some_and(|item| item.liked_by_me)))
                                            .attr("type", "button")
                                            .attr("aria-label", "Нравится")
                                            .attr("title", "Поставить или убрать лайк")
                                            .child(html!("span", {
                                                .class("presentation-like-heart")
                                                .attr("aria-hidden", "true")
                                                .text(if greeting.liked_by_me { "♥" } else { "♡" })
                                            }))
                                            .child(html!("span", {.text(&greeting.like_count.to_string())}))
                                            .event(clone!(state => move |_: events::Click| {
                                                let current = state.clone();
                                                spawn_local(async move { toggle_greeting_like(current, number).await; });
                                            }))
                                        }))
                                    } else { None }
                                })))
                                .child_signal(state.leaderboard.signal_cloned().map(move |entries| {
                                    if index == count && count > 0 {
                                        Some(html!("section", {
                                            .class("presentation-leaderboard")
                                            .child(html!("h3", {.text("Пятёрка самых любимых поздравлений")}))
                                            .children(entries.iter().enumerate().map(|(rank, entry)| {
                                                html!("div", {
                                                    .class("leaderboard-row")
                                                    .child(html!("span", {.class("leaderboard-rank").text(&(rank + 1).to_string())}))
                                                    .child(avatar_dom(&entry.display_name, "", entry.avatar_url.clone()))
                                                    .child(html!("strong", {.text(&entry.display_name)}))
                                                    .child(html!("span", {.class("leaderboard-likes").text(&format!("♥ {}", entry.like_count))}))
                                                })
                                            }))
                                        }))
                                    } else { None }
                                }))
                            }))
                        })))
                        .child(html!("div", {
                            .class("presentation-controls")
                            .child(html!("button", {
                                .class("secondary")
                                .attr("type", "button")
                                .attr("aria-label", "Предыдущее поздравление")
                                .attr("autofocus", "")
                                .text("← Назад")
                                                                .event(clone!(state => move |_: events::Click| {
                                    let current = state.presentation_index.get();
                                    if current > 0 { set_presentation_index(&state, current - 1); }
                                }))
                            }))
                            .child(html!("button", {
                                .class("secondary")
                                .attr("type", "button")
                                .attr("aria-label", "Следующее поздравление")
                                .text("Вперёд →")
                                .event(clone!(state => move |_: events::Click| {
                                    let current = state.presentation_index.get();
                                    let total = state.greetings.lock_ref().len();
                                    if current < total { set_presentation_index(&state, current + 1); }
                                }))
                            }))
                        }))
                        .child(html!("div", {
                            .class("presentation-audio-controls")
                            .class("presentation-audio-floating")
                            .child(html!("button", {
                                .class("secondary")
                                .class("icon-control")
                                .attr("type", "button")
                                .attr("aria-label", "Пауза или продолжение презентации")
                                .text_signal(state.presentation_paused.signal().map(|paused| if paused { "▶" } else { "Ⅱ" }))
                                .event(clone!(state => move |_: events::Click| toggle_presentation_pause(state.clone())))
                            }))
                            .child(html!("button", {
                                .class("secondary")
                                .class("icon-control")
                                .attr("type", "button")
                                .attr("aria-label", "Включить или выключить звук")
                                 .text_signal(state.music_muted.signal().map(|muted| if muted { "◖×" } else { "◖))" }))
                                .event(clone!(state => move |_: events::Click| toggle_music_mute(state.clone())))
                            }))
                            .child(html!("label", {
                                .class("volume-control")
                                .attr("aria-label", "Громкость")
                                .child(html!("span", { .attr("aria-hidden", "true").text("♪") }))
                                .child(html!("input", {
                                    .attr("type", "range")
                                    .attr("min", "0")
                                    .attr("max", "1")
                                    .attr("step", "0.05")
                                    .attr("aria-label", "Громкость музыки")
                                    .prop("value", &state.music_volume.get().to_string())
                                    .event(clone!(state => move |event: events::Input| {
                                        if let Some(target) = event.target() {
                                            if let Ok(input) = target.dyn_into::<HtmlInputElement>() {
                                                set_music_volume(&state, input.value_as_number());
                                            }
                                        }
                                    }))
                                }))
                            }))
                        }))
                        .child(html!("div", {
                            .class("presentation-footer-controls")
                            .child(html!("button", {
                                .class("secondary")
                                .attr("type", "button")
                                .text("Повторить")
                                .event(clone!(state => move |_: events::Click| {
                                    set_presentation_index(&state, 0);
                                    state.presentation_paused.set(false);
                                    play_presentation_audio(state.clone());
                                }))
                            }))
                            .child(html!("button", {
                                .class("primary")
                                .attr("type", "button")
                                .text("Вернуться к ёлке")
                                                                .event(clone!(state => move |_: events::Click| exit_presentation(state.clone())))
                            }))
                        }))
                    }))
                }))
            }
        })))
    })
}
