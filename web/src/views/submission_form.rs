//! Форма отправки поздравления.

use crate::api::post_json;
use crate::data::{load_campaign, load_greetings};
use crate::dialog::{
    close_submission, mount_modal, restore_dialog_focus, DialogClose, SUBMISSION_DIALOG_ID,
};
use crate::draft::clear_draft;
use crate::prelude::*;
use crate::state::{ActiveDialog, AppState};
use crate::styles;
use crate::util::{set_note, set_submission_note};
use crate::views::components::field_with_disabled;
use crate::views::tree_rules::{
    can_submit, phase_of, submission_dialog_open, NOTE_SUBMISSIONS_CLOSED,
};
use futures_signals::signal::Signal;

/// Нативное событие отмены диалога выбора файла.
struct FilePickerCancel;

impl dominator::traits::StaticEvent for FilePickerCancel {
    const EVENT_TYPE: &'static str = "cancel";

    fn unchecked_from_event(_: web_sys::Event) -> Self {
        Self
    }
}

fn clear_avatar_selection(state: &AppState, selected_file: &Mutable<Option<gloo_file::Blob>>) {
    selected_file.set(None);
    state.submission.avatar_data_url.set(None);
}

/// Открывает форму. Сам диалог строит `submission_dialog` в дереве участника.
pub(crate) fn show_form(state: AppState) {
    let phase = phase_of(&state.greetings_projection.lock_ref());
    if can_submit(phase) && state.authenticated_session().is_some() {
        state.active_dialog.set(Some(ActiveDialog::Submission));
    }
}

/// Диалог формы как реактивный потомок: Dominator создаёт узел только для активного
/// состояния Submission и удаляет его вместе со слушателями при смене состояния.
pub(crate) fn submission_dialog(state: &AppState) -> impl Signal<Item = Option<Dom>> {
    let state = state.clone();
    // Форма существует только пока и запрошена, и фаза — Writing: смена фазы
    // по SSE убирает диалог вместе со слушателями, без ручной проверки.
    map_ref! {
        let active = state.active_dialog.signal_cloned(),
        let phase = state.greetings_projection.signal_ref(phase_of) =>
            submission_dialog_open(matches!(active, Some(ActiveDialog::Submission)), *phase)
    }
    .dedupe()
    .map(clone!(state => move |open| open.then(|| dialog(&state))))
}

/// Наблюдатель за фазой: когда приём поздравлений закрыт, снимает запрос формы
/// (иначе `active_dialog` остался бы `Submission`) и сообщает об этом участнику.
/// Черновик в локальном хранилище не трогается.
pub(crate) fn watch_submission_phase(state: &AppState) {
    let observer_state = state.clone();
    let phases = state.greetings_projection.signal_ref(phase_of).dedupe();
    state.app_tasks.clone().spawn(phases.for_each(move |phase| {
        let requested = matches!(
            observer_state.active_dialog.get_cloned(),
            Some(ActiveDialog::Submission)
        );
        if requested && !can_submit(phase) {
            crate::dialog::close_submission(&observer_state);
            if phase.is_some() {
                crate::util::set_note(&observer_state, NOTE_SUBMISSIONS_CLOSED);
            }
        }
        async {}
    }));
}

fn dialog(state: &AppState) -> Dom {
    let form_state = state.clone();
    let close_element = Mutable::new(None::<HtmlElement>);
    let submit_element = Mutable::new(None::<HtmlElement>);
    let avatar_file = Mutable::new(None::<gloo_file::Blob>);
    let subject_id = state
        .current_session()
        .map(|session| session.user.subject_id.clone())
        .unwrap_or_default();
    html!("dialog", {
        .class(styles::overlay())
        .attr("id", SUBMISSION_DIALOG_ID)
        .after_inserted(mount_modal)
        .after_removed(clone!(state => move |_| restore_dialog_focus(&state)))
        .event(clone!(state => move |_: DialogClose| {
            if state.active_dialog.get_cloned() == Some(ActiveDialog::Submission) {
                close_submission(&state);
            }
        }))
        .attr("aria-modal", "true")
        .attr("aria-labelledby", "submission-title")
        .event(clone!(form_state => move |event: crate::dialog::AppKeyDown| {
            if event.key().as_deref() == Some("Escape") {
                event.prevent_default();
                close_submission(&form_state);
            }
        }))
        .child(html!("section", {
            .class(styles::submission_dialog_box())
            .child(crate::dialog::focus_sentinel(clone!(submit_element => move || {
                if let Some(element) = submit_element.get_cloned() {
                    let _ = element.focus();
                }
            })))
            .child(html!("button", {
                .class(styles::close())
                .attr("type", "button")
                .attr("aria-label", "Закрыть форму поздравления")
                .after_inserted(clone!(close_element => move |element| close_element.set(Some(element))))
                .text("×")
                .event(clone!(form_state => move |_: events::Click| {
                    close_submission(&form_state);
                }))
            }))
            .child(html!("div", {
                .class(styles::kicker())
                .style("text-align", "center")
                .style("display", "var(--sf-kicker,block)")
                .text("YOUR PERSONAL ORNAMENT")
            }))
            .child(html!("h2", {
                .class(styles::dialog_title())
                .style("text-align", "center")
                .attr("id", "submission-title")
                .text("Добавь своё пожелание")
            }))
            .child(html!("p", {
                .class(styles::muted_in_dialog())
                .style("text-align", "center")
                .text("После публикации пожелание не редактируется и появляется у всей команды.")
            }))
            .child(field_with_disabled("Фамилия", "Твоя фамилия", state.submission.name.clone(), false, Some(form_state.clone()), Some(subject_id.clone()), form_state.session_ended_signal()))
            .child(field_with_disabled("Имя", "Твоё имя", state.submission.first_name.clone(), false, Some(form_state.clone()), Some(subject_id.clone()), form_state.session_ended_signal()))
            .child(html!("label", { .class(styles::form_field_label()).text("Фотография (необязательно)") .child(html!("input", {
                .class(styles::form_file_input())
                .attr("type", "file").attr("accept", "image/jpeg,image/png,image/webp")
                .prop_signal("disabled", form_state.session_ended_signal())
                .future(avatar_file.signal_cloned().map_future(clone!(form_state => move |file| async move {
                    match file {
                        Some(file) => Some(gloo_file::futures::read_as_data_url(&file).await),
                        None => None,
                    }
                })).for_each(clone!(form_state => move |result| {
                    match result {
                        Some(Some(Ok(data))) => {
                            form_state.submission.avatar_data_url.set(Some(data));
                            set_submission_note(&form_state, "Фотография добавлена");
                        }
                        Some(Some(Err(_))) => {
                            set_submission_note(&form_state, "Не удалось прочитать фотографию");
                        }
                        _ => {}
                    }
                    async {}
                })))
                .event(clone!(form_state, avatar_file => move |event: events::Change| {
                    let Some(input) = event.target().and_then(|target| target.dyn_into::<HtmlInputElement>().ok()) else { return; };
                    // Updating the signal cancels any older file read in map_future.
                    clear_avatar_selection(&form_state, &avatar_file);

                    let Some(file) = input.files().and_then(|files| files.get(0)) else {
                        return;
                    };
                    let file = gloo_file::Blob::from(file);
                    if file.size() > 1024 * 1024 {
                        input.set_value("");
                        set_submission_note(&form_state, "Фотография должна быть не больше 1 МБ");
                        return;
                    }
                    if !matches!(file.raw_mime_type().as_str(), "image/jpeg" | "image/png" | "image/webp") {
                        input.set_value("");
                        set_submission_note(&form_state, "Поддерживаются только JPEG, PNG и WebP");
                        return;
                    }
                    avatar_file.set(Some(file));
                }))
                .event(clone!(form_state, avatar_file => move |_: FilePickerCancel| {
                    clear_avatar_selection(&form_state, &avatar_file);
                }))
            })) }))
            .child(field_with_disabled("Твоё поздравление", "Пусть в новом году...", state.submission.message.clone(), true, Some(form_state.clone()), Some(subject_id.clone()), form_state.session_ended_signal()))
            .child(html!("div", {
                .class(styles::note())
            .attr("data-testid", "status-note")
                .text_signal(state.submission.notice.signal_cloned())
            }))
            .child(html!("button", {
                .class(styles::submission_submit())
                .style("position", "relative")
                .attr("type", "button")
                .attr("aria-label", "Опубликовать")
                .attr_signal("aria-busy", crate::browser::aria_bool(state.submission.submitting.signal()))
                .child(html!("span", {
                    .style_signal("opacity", state.submission.submitting.signal().map(|pending| if pending { "0" } else { "1" }))
                    .text("Опубликовать")
                }))
                .child(crate::views::components::button_spinner(state.submission.submitting.signal()))
                .after_inserted(clone!(submit_element => move |element| submit_element.set(Some(element))))
                .prop_signal("disabled", map_ref! {
                    let submitting = state.submission.submitting.signal(),
                    let ended = form_state.session_ended_signal() => *submitting || *ended
                })
                                .event(clone!(form_state => move |_: events::Click| {
                    if form_state.submission.submitting.get() || form_state.authenticated_session().is_none() {
                        return;
                    }
                    let surname = form_state.submission.name.get_cloned();
                    let first_name = form_state.submission.first_name.get_cloned();
                    if surname.trim().is_empty() || surname.chars().count() > 80 || first_name.trim().is_empty() || first_name.chars().count() > 80 {
                        set_submission_note(&form_state, "Укажи фамилию и имя (до 80 символов каждое)");
                        return;
                    }
                    let message = form_state.submission.message.get_cloned();
                    if message.trim().is_empty() || message.chars().count() > 500 {
                        set_submission_note(&form_state, "Поздравление должно содержать от 1 до 500 символов");
                        return;
                    }
                    form_state.submission.submitting.set(true);
                    let Some(session) = form_state.authenticated_session() else {
                        form_state.submission.submitting.set(false);
                        return;
                    };
                    let csrf = form_state.csrf();
                    let current = form_state.clone();
                    let subject_id = session.user.subject_id.clone();

                    // Greeting creation is a server mutation. Keep the POST waiter
                    // alive across session reset, but apply its result only to its
                    // originating authenticated Session.
                    form_state.app_tasks.clone().spawn(async move {
                        let body = serde_json::json!({
                            "surname": surname,
                            "first_name": first_name,
                            "avatar_data_url": current.submission.avatar_data_url.get_cloned(),
                            "message": message
                        });
                        match post_json::<serde_json::Value>("/api/greetings", &body, Some(&csrf)).await {
                            Ok(_) if current.holds_session(&session) => {
                                set_note(&current, "Поздравление опубликовано! ✨");
                                clear_draft(&subject_id);
                                current.submission.name.set(String::new());
                                current.submission.first_name.set(String::new());
                                current.submission.avatar_data_url.set(None);
                                current.submission.message.set(String::new());
                                current.submission.submitting.set(false);
                                close_submission(&current);

                                // Follow-up reads are idempotent and remain session-scoped.
                                let refresh_state = current.clone();
                                current.session_tasks.clone().spawn(async move {
                                    load_greetings(refresh_state.clone()).await;
                                    load_campaign(refresh_state).await;
                                });
                            }
                            Ok(_) => {
                                if current
                                    .current_session()
                                    .is_some_and(|active| Rc::ptr_eq(&active, &session))
                                {
                                    current.submission.submitting.set(false);
                                }
                            }
                            Err(error) if current.holds_session(&session) => {
                                current.submission.submitting.set(false);
                                crate::util::end_current_session_for_error(&current, &error);
                                if !error.ends_session() {
                                    set_submission_note(&current, error);
                                }
                            }
                            Err(_) => {
                                if current
                                    .current_session()
                                    .is_some_and(|active| Rc::ptr_eq(&active, &session))
                                {
                                    current.submission.submitting.set(false);
                                }
                            }
                        }
                    });
                }))
            }))
            .child(crate::dialog::focus_sentinel(clone!(close_element => move || {
                if let Some(element) = close_element.get_cloned() {
                    let _ = element.focus();
                }
            })))
        }))
    })
}
