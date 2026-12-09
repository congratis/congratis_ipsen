//! Согласование идентичности между вкладками одного браузера.
//!
//! Cookie сессии одна на все вкладки, поэтому у браузера в каждый момент одна активная
//! идентичность: администратор, участник А или участник Б. Вход в одной вкладке меняет
//! её для всех, но сами вкладки об этом не знают: cookie `HttpOnly`, а их собственное
//! состояние (`Auth`) устарело. Здесь вкладки сообщают друг другу «cookie сменилась»,
//! а что именно изменилось, каждая выясняет у сервера (`/api/me`).
//!
//! Устройство такое же, как у остального realtime: слушатели ничего не решают, а лишь
//! поднимают монотонный счётчик; решение чистое (`auth_flow::decide_cookie_sync`),
//! исполняет его единственный конвейер сигналов. В сообщении нет ничего, кроме факта
//! смены: ни пользователя, ни CSRF-токена.

use crate::prelude::*;
use crate::realtime::{bump_revision, revisions_after_subscription};
use crate::session::sync_cookie_with_other_tab;
use crate::state::AppState;
use crate::util::drive_both;
use std::any::Any;
use std::cell::Cell;
use wasm_bindgen::JsValue;
use web_sys::{BroadcastChannel, StorageEvent};

/// Канал общий для вкладок одного origin и одного профиля браузера, то есть ровно для
/// тех вкладок, у которых общая cookie.
const CHANNEL_NAME: &str = "congratis.identity";

/// Ключ запасного пути: запись в `localStorage` будит событие `storage` во всех *других*
/// документах того же origin (в записавшем оно не приходит, поэтому эха нет). Значение —
/// только одноразовая метка, чтобы каждая запись отличалась от предыдущей и событие
/// гарантированно приходило; смысла в нём нет.
const STORAGE_KEY: &str = "congratis.identity.changed";

/// Единственное сообщение канала. Тело фиксировано: получатель ничему не верит на слово
/// и всё равно спрашивает сервер.
const IDENTITY_CHANGED: &str = "identity_changed";

/// Два счётчика, соединяющие бизнес-логику с каналом: логика ничего не знает о браузере,
/// канал ничего не знает о логике. Счётчики переживают смену сессии (как
/// `RealtimeState::reconcile_revision`): сброс позволил бы устаревшему сообщению
/// выглядеть новым.
#[derive(Clone)]
pub(crate) struct TabSync {
    /// Эта вкладка сама сменила cookie: об этом нужно сообщить остальным.
    announced: Mutable<u32>,
    /// Другая вкладка сообщила, что сменила cookie.
    heard: Mutable<u32>,
}

impl TabSync {
    pub(crate) fn new() -> Self {
        Self {
            announced: Mutable::new(0),
            heard: Mutable::new(0),
        }
    }

    /// Сообщает остальным вкладкам, что cookie этого браузера могла смениться.
    /// Вызывается только после собственного входа или выхода, но не после реакции на чужой:
    /// иначе вкладки бесконечно перекликались бы.
    pub(crate) fn announce(&self) {
        bump_revision(&self.announced);
    }
}

/// Сообщение канала означает «cookie сменилась»? Всё остальное игнорируется.
fn is_identity_change(data: Option<String>) -> bool {
    data.as_deref() == Some(IDENTITY_CHANGED)
}

fn message_text(event: &web_sys::Event) -> Option<String> {
    event
        .dyn_ref::<MessageEvent>()
        .and_then(|message| message.data().as_string())
}

/// Исходящие: каждое собственное изменение cookie становится одним сообщением.
/// Значение счётчика на момент подписки — снимок, а не событие (`None`).
fn outgoing(
    announced: &Mutable<u32>,
    send: impl Fn() + 'static,
) -> impl Future<Output = ()> + 'static {
    revisions_after_subscription(announced).for_each(move |bump| {
        if bump.is_some() {
            send();
        }
        async {}
    })
}

/// Входящие: каждое чужое изменение cookie становится одной сверкой. `map_future`
/// отбрасывает сверку, которая ещё в полёте, когда приходит следующее сообщение, поэтому
/// ответ `/api/me`, снятый до последней смены, ничего не перезапишет.
fn incoming<F, Fut>(heard: &Mutable<u32>, sync: F) -> impl Future<Output = ()> + 'static
where
    F: Fn() -> Fut + 'static,
    Fut: Future<Output = ()> + 'static,
{
    revisions_after_subscription(heard)
        .map_future(move |bump| {
            let work = bump.map(|_| sync());
            async move {
                if let Some(work) = work {
                    work.await;
                }
            }
        })
        .for_each(|_| async {})
}

/// Как вкладка сообщает остальным и слушает их: функция отправки и всё, чем владеет
/// подключение (слушатели, канал). Конвейер владеет парой, пока жива вкладка.
type Link = (Box<dyn Fn()>, Box<dyn Any>);

/// Основной путь: `BroadcastChannel`. Сообщение — только факт смены.
fn broadcast_link(heard: &Mutable<u32>) -> Option<Link> {
    let channel = BroadcastChannel::new(CHANNEL_NAME).ok()?;

    let heard = heard.clone();
    let listener = gloo_events::EventListener::new(channel.unchecked_ref(), "message", {
        move |event: &web_sys::Event| {
            if is_identity_change(message_text(event)) {
                bump_revision(&heard);
            }
        }
    });

    let sender = channel.clone();
    let send = move || {
        // Канал не гарантирует доставку закрытой вкладке; потеря сообщения не страшна,
        // получатель всё равно сверится при следующей ошибке или событии.
        let _ = sender.post_message(&JsValue::from_str(IDENTITY_CHANGED));
    };
    Some((Box::new(send), Box::new((channel, listener))))
}

/// Запасной путь для браузеров, где `BroadcastChannel` нет или его создание запрещено:
/// событие `storage`. Тот же смысл сообщения — «cookie сменилась», ни пользователя, ни
/// CSRF-токена. Без доступа к `localStorage` (запрещён политикой, переполнен) пути нет.
fn storage_link(heard: &Mutable<u32>) -> Option<Link> {
    let window = web_sys::window()?;
    let storage = window.local_storage().ok()??;

    let heard = heard.clone();
    let listener = gloo_events::EventListener::new(&window, "storage", move |event| {
        let Some(change) = event.dyn_ref::<StorageEvent>() else {
            return;
        };
        if is_identity_storage_event(change.key().as_deref(), change.new_value().as_deref()) {
            bump_revision(&heard);
        }
    });

    let sequence = Cell::new(0_u32);
    let send = move || {
        sequence.set(sequence.get().wrapping_add(1));
        let stamp = storage_stamp(js_sys::Date::now(), sequence.get(), js_sys::Math::random());
        // Переполненное или запрещённое хранилище — та же потеря сообщения, что и выше.
        let _ = storage.set_item(STORAGE_KEY, &stamp);
    };
    Some((Box::new(send), Box::new(listener)))
}

/// Запись `STORAGE_KEY` с новым значением — чужое объявление. Удаление ключа
/// (`new_value == None`) и любые другие ключи игнорируются.
fn is_identity_storage_event(key: Option<&str>, new_value: Option<&str>) -> bool {
    key == Some(STORAGE_KEY) && new_value.is_some()
}

/// Одноразовая метка записи. Две вкладки могут писать в одну и ту же миллисекунду, а запись
/// того же значения событие не вызывает, поэтому в метку входят счётчик и случайное число.
fn storage_stamp(now_ms: f64, sequence: u32, random: f64) -> String {
    format!("{now_ms:.0}:{sequence}:{random}")
}

/// Подключает вкладку к остальным: `BroadcastChannel`, а если его нет — `storage`.
/// Только один путь, чтобы получатель не сверялся дважды на одно изменение. Браузер без
/// обоих остаётся без мгновенной синхронизации; остальные пути (ошибка транспорта,
/// `session_revoked`) продолжают работать, поэтому это не ошибка.
pub(crate) fn start_tab_sync(state: AppState) {
    let Some((send, owned)) =
        broadcast_link(&state.tabs.heard).or_else(|| storage_link(&state.tabs.heard))
    else {
        return;
    };

    let sync_state = state.clone();
    let pipeline = drive_both(
        outgoing(&state.tabs.announced, send),
        incoming(&state.tabs.heard, move || {
            sync_cookie_with_other_tab(sync_state.clone())
        }),
    );

    // Канал и слушатель живут ровно столько, сколько конвейер: его владеет `app_tasks`.
    state.app_tasks.clone().spawn(async move {
        let _owned = owned;
        pipeline.await;
    });
}

#[cfg(test)]
mod tests {
    use super::{
        incoming, is_identity_change, is_identity_storage_event, outgoing, storage_stamp, TabSync,
        IDENTITY_CHANGED, STORAGE_KEY,
    };
    use crate::realtime::bump_revision;
    use std::cell::{Cell, RefCell};
    use std::future::{poll_fn, Future};
    use std::pin::{pin, Pin};
    use std::rc::Rc;
    use std::task::{Context, Poll, Waker};

    fn poll_once(future: Pin<&mut impl Future<Output = ()>>) -> Poll<()> {
        future.poll(&mut Context::from_waker(Waker::noop()))
    }

    #[test]
    fn only_the_identity_message_is_recognised() {
        assert!(is_identity_change(Some(IDENTITY_CHANGED.to_owned())));
        assert!(!is_identity_change(Some("something else".to_owned())));
        assert!(!is_identity_change(Some(String::new())));
        assert!(!is_identity_change(None));
    }

    #[test]
    fn announcing_raises_the_outgoing_counter_and_never_the_incoming_one() {
        let tabs = TabSync::new();
        tabs.announce();
        tabs.announce();
        assert_eq!(tabs.announced.get(), 2);
        assert_eq!(tabs.heard.get(), 0);
    }

    #[test]
    fn every_local_announcement_is_sent_once() {
        let tabs = TabSync::new();
        let sent = Rc::new(Cell::new(0));
        let counted = sent.clone();
        let mut pipeline = pin!(outgoing(&tabs.announced, move || {
            counted.set(counted.get() + 1)
        }));
        assert_eq!(poll_once(pipeline.as_mut()), Poll::Pending);
        assert_eq!(sent.get(), 0);

        tabs.announce();
        assert_eq!(poll_once(pipeline.as_mut()), Poll::Pending);
        assert_eq!(sent.get(), 1);
        assert_eq!(poll_once(pipeline.as_mut()), Poll::Pending);
        assert_eq!(sent.get(), 1, "no new announcement, no new message");
    }

    /// A reconciliation whose end is decided by hand, so a test chooses who finishes when.
    type Gate = Rc<Cell<bool>>;

    fn gated(gate: Gate, finished: Rc<RefCell<Vec<usize>>>, id: usize) -> impl Future<Output = ()> {
        poll_fn(move |_| {
            if gate.get() {
                finished.borrow_mut().push(id);
                Poll::Ready(())
            } else {
                Poll::Pending
            }
        })
    }

    #[test]
    fn a_newer_message_supersedes_the_reconciliation_in_flight() {
        let tabs = TabSync::new();
        let finished = Rc::new(RefCell::new(Vec::new()));
        let gates: Vec<Gate> = (0..2).map(|_| Rc::new(Cell::new(false))).collect();
        let started = Rc::new(Cell::new(0));

        let (queue, record, counted) = (gates.clone(), finished.clone(), started.clone());
        let mut pipeline = pin!(incoming(&tabs.heard, move || {
            let id = counted.get();
            counted.set(id + 1);
            gated(queue[id].clone(), record.clone(), id)
        }));
        assert_eq!(poll_once(pipeline.as_mut()), Poll::Pending);
        assert_eq!(started.get(), 0);

        bump_revision(&tabs.heard);
        assert_eq!(poll_once(pipeline.as_mut()), Poll::Pending);
        bump_revision(&tabs.heard);
        assert_eq!(poll_once(pipeline.as_mut()), Poll::Pending);
        assert_eq!(started.get(), 2);

        // The abandoned reconciliation could finish now; it must not.
        gates[0].set(true);
        gates[1].set(true);
        assert_eq!(poll_once(pipeline.as_mut()), Poll::Pending);
        assert_eq!(*finished.borrow(), vec![1], "only the latest one completes");
    }

    #[test]
    fn only_a_write_of_our_key_is_a_storage_announcement() {
        assert!(is_identity_storage_event(
            Some(STORAGE_KEY),
            Some("1:1:0.5")
        ));
        // Removing the key, or touching any other one, says nothing about the cookie.
        assert!(!is_identity_storage_event(Some(STORAGE_KEY), None));
        assert!(!is_identity_storage_event(Some("draft:1"), Some("x")));
        assert!(!is_identity_storage_event(None, Some("x")));
    }

    #[test]
    fn two_tabs_writing_in_the_same_millisecond_still_differ() {
        // Writing a value equal to the stored one raises no `storage` event.
        let now = 1_700_000_000_000.0;
        let stamps = [
            storage_stamp(now, 1, 0.25),
            storage_stamp(now, 2, 0.25),
            storage_stamp(now, 1, 0.75),
        ];
        assert_eq!(stamps[0], "1700000000000:1:0.25");
        assert!(stamps[0] != stamps[1] && stamps[0] != stamps[2] && stamps[1] != stamps[2]);
    }
}
