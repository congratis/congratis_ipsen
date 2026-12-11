# congratis-web: текущая структура модулей

Этот документ описывает фактическую структуру `web/src` на текущей ветке, а не целевую
структуру будущего рефакторинга. Имена модулей и файлов сверяются с деревом исходников.

## Точка входа и модули

```text
src/
├── lib.rs                  WASM entry point; установка стилей, AppState и root DOM
├── app.rs                  Screen, screen_for, render и watch_routes
├── route.rs                Route и разбор hash URL
├── state.rs                AppState, Remote<T>, dialog и feature state
├── models.rs               API DTO re-exports и реактивные модели строк
├── prelude.rs              общие импорты Dominator, futures-signals и web APIs
├── api.rs                  HTTP-клиент, API errors и JSON helpers
├── auth_flow.rs            чистые решения о переходах аутентификации (`resolve`, `decide_probe`,
│                           `decide_cookie_sync`) и порядок чтений `/api/me` как значение
│                           (`ReadOrder`, `judge_cookie_read`)
├── session.rs              start_auth_driver, install_session, begin_invitation, logout,
│                           start_session_driver, apply_probe, reset_session_state,
│                           run_session и load_session_data
├── data.rs                 загрузка/reconciliation данных, likes и sync_keyed
├── realtime/
│   ├── mod.rs              realtime state и общие exports
│   ├── sse.rs              `run`: SSE-поток, сверка данных и зонд одной сессии
│   ├── tabs.rs             `BroadcastChannel` (запасной путь — событие `storage`): вкладки одного
│   │                       браузера сообщают о смене cookie
│   └── presence.rs         WebSocket presence
├── presentation.rs         слайды, таймеры, аудио и lifecycle презентации
├── dialog.rs               управление <dialog>, focus trap и keyboard handling
├── browser.rs              DOM/browser helpers, clipboard, download и input binding
├── avatars.rs              preload и очистка preload аватаров
├── draft.rs                восстановление черновика из localStorage
├── util.rs                 уведомления, trace и cancelable task utilities
├── icons.rs                inline SVG icons
├── styles/
│   ├── mod.rs
│   ├── engine.rs
│   ├── tokens.rs
│   ├── global.rs
│   └── parts.rs
└── views/
    ├── mod.rs
    ├── components.rs
    ├── ornaments.rs
    ├── landing.rs
    ├── submission_form.rs
    ├── admin/
    │   ├── mod.rs
    │   ├── login.rs
    │   ├── screen.rs
    │   ├── header.rs
    │   ├── sidebar.rs
    │   ├── campaigns.rs
    │   ├── detail.rs
    │   ├── phase_panel.rs
    │   ├── participants.rs
    │   ├── links_page.rs
    │   ├── links_dialog.rs
    │   └── feedback.rs
    └── participant/
        ├── mod.rs
        ├── scene.rs
        ├── hero.rs
        ├── hello.rs
        ├── toolbar.rs
        ├── progress.rs
        ├── cta.rs
        ├── writing.rs
        ├── voting.rs
        ├── feed.rs
        ├── activity.rs
        ├── greeting_dialog.rs
        └── presentation/
            ├── mod.rs
            ├── slide.rs
            ├── controls.rs
            └── leaderboard.rs
```

## Поток запуска и сессии

1. `lib.rs::main` создаёт `AppState` и запускает `watch_routes`, `start_auth_driver`,
   `start_session_driver`, `start_tab_sync`, `watch_presence_events` и `util::watch_timed_notices`,
   затем монтирует `app::render`.
   Обработчик клавиатуры диалогов подключается на корневом элементе в `render`.
   `watch_routes` синхронно начинает обмен приглашения, если оно есть в URL.
2. `session::start_auth_driver` подписан на `Auth` через `map_future`: пока состояние
   `Auth::Restoring`, он проверяет cookie через `/api/me`; смена состояния отбрасывает
   этот GET. Для URL приглашения `Auth` уже вышло из `Restoring`, поэтому восстановление
   не идёт параллельно с exchange. Решение, чем закончить обмен приглашения, принимает
   чистая `auth_flow::resolve`.
3. После успешной аутентификации `install_session` только меняет `Auth`. Всё, чем владеет
   сессия, запускает `start_session_driver`: он подписан на идентичность сессии в `Auth`
   (`SessionId`, `dedupe`) и при появлении новой сессии запускает в `session_tasks`
   `run_session`. Идентичность не меняется на время обмена приглашения и после неудачного
   обмена, поэтому ничего не перезапускается. `run_session` загружает campaign summary
   (если нужно), greetings и activity, для admin — campaigns, затем отдаёт управление
   `sse::run`.
4. `sse::run` — одно будущее на сессию: оно владеет `EventSource` и ведёт сверку данных
   (`reconciler`) и зонд сессии (`session_probe`). Подписка нигде больше не хранится.
5. `reset_session_state` отменяет `session_tasks`, а с ними и `run_session`, до очистки
   пользовательского состояния. Отмена синхронно запрещает любой дальнейший код внутри
   и при ближайшем пробуждении дропает будущее, закрывая `EventSource`. Invitation
   exchange устанавливает сессию тем же путём.
6. **Одна браузерная среда — одна активная идентичность.** Cookie общая для всех вкладок
   браузера, а `HttpOnly`-cookie вкладке не видна, поэтому вход в одной вкладке (обмен
   приглашения, вход админа) или выход меняют идентичность для всех. Вкладка, сменившая
   cookie, поднимает счётчик `TabSync::announce` (после ответа POST, если он мог сменить
   cookie: `auth_flow::sign_in_may_have_changed_cookie`, `logout_cleared_cookie`).
   `realtime::tabs` пересылает это как сообщение без данных по `BroadcastChannel`, а если его
   нет или он запрещён, записью одноразовой метки в `localStorage` (событие `storage` приходит
   только другим вкладкам, так что эха нет; активен один путь, чтобы не сверяться дважды);
   остальные вкладки спрашивают `/api/me`, чистая `auth_flow::decide_cookie_sync` решает, что это
   значит для показанной идентичности (`Unchanged`, `Switch`, `SignedOut`, `Ended`,
   `Failed`), и `session::apply_cookie_sync` применяет решение через те же `install_session` /
   `reset_session_state`. Состояние страницы участника не привязано к приглашению: оно
   выводится из `Auth`. Вкладка на экране приглашения, получившая `Switch`, уходит с него
   тем же `invitation_accepted`. Новое сообщение вытесняет сверку в полёте (`map_future`),
   а реакция на чужое сообщение сама ничего не объявляет, поэтому вкладки не перекликаются.
   Чтения `/api/me` для сверки cookie (чужое сообщение, собственный POST, выход, зонд SSE,
   восстановление при загрузке) упорядочены общим `CookieReads`: номер берётся при отправке,
   ответ более раннего чтения не применяется после более позднего. `map_future` вытесняет
   сверки лишь внутри одного конвейера, а `is_same_transition` не замечает
   `Anonymous` -> `Anonymous` и к тому же мешал бы более новому ответу исправить то, что
   успел изменить более старый, поэтому ответ решается относительно *текущего* `Auth`
   (`session::settle_cookie_read`). Если идёт собственный обмен приглашения, ответ ждёт его
   сверки (`mark_auth_reconcile`). Собственный вход или выход (`AppState::cookie_changed_here`)
   обесценивает все чтения, начатые до него: они могли быть сняты со старой cookie. Зонд,
   обогнанный более поздним чтением, не несёт решения о смене идентичности (`settle_probe`),
   но по-прежнему отвечает за транспорт.
   Если оба пути недоступны или сообщение потеряно, идентичность всё равно сверяется при
   ошибке транспорта: `decide_probe` переустанавливает сессию, если cookie принадлежит другому.

## Направление зависимостей

Основные зависимости направлены от UI к инфраструктуре:

`views → app / presentation / dialog / realtime → data / session / api → state / models`.

Это схема ответственности, а не требование, чтобы каждый модуль импортировал только
соседний уровень. Общие browser и util helpers используются несколькими слоями.
Нижние слои не должны импортировать `views`.

## Реактивные соглашения

- **Списки** greetings, campaigns, campaign participants и activity хранятся как
  `MutableVec`. `data::sync_keyed` сопоставляет строки по стабильному ключу,
  перемещает существующие модели, обновляет их поля на месте и удаляет отсутствующие.
  Так сохраняются `Mutable` handles и DOM-поддеревья; live-поля сохраняются, если
  конкретный `update_from` их не перезаписывает. Записи без `Mutable`-полей (activity)
  заменяются на месте через `set_cloned`, когда изменились.
- **Снимки целиком**: `leaderboard` (топ-3 подиума) и `invite_urls` (одноразовые ссылки,
  которые показываются один раз) остаются `Mutable<Vec<_>>`: у их элементов нет идентичности,
  которую стоило бы сохранять между обновлениями, список заменяется целиком.
- **Лайки** оптимистично обновляют реактивную строку. На время запроса допускается
  только один запрос для одного поздравления; успех применяет серверный
  `LikeResponse`, ошибка восстанавливает точный pre-request snapshot.
- **Корневой рендер** сравнивает `Screen` через `dedupe_cloned`: изменение URL внутри
  того же экрана не пересобирает приложение. Выбор экрана изолирован в чистой
  `screen_for` и покрыт unit-тестами.
- **Фоновые задачи** имеют владельца. Session tasks отменяются при сбросе сессии;
  загрузка данных, сверка и зонд сессии по SSE живут в одной задаче `run_session`
  в `session_tasks`; app-level watchers живут
  столько же, сколько приложение. Не добавлять бесхозные задачи, изменяющие session state.
- **Жизненный цикл сессии** выводится из `Auth`, а не вызывается вручную. Задача сессии
  живёт в `session_tasks`, а не в `map_future`: загрузчики применяют успешный ответ без
  проверки сессии и полагаются на синхронную отмену в `reset_session_state`, тогда как
  `map_future` отбросил бы будущее только на следующем опросе сигнала.
- **Конец сессии** один: подтверждённо мёртвая сессия (ответ зонда, 401 или
  `SessionReplaced` от любого запроса) уходит через `session::end_session_to_login`:
  сброс состояния сессии, `Auth::Anonymous`, причина в заметке экрана входа. Запросы
  входят через `util::end_session_for_request`, который завершает только ту сессию,
  что ещё держит `Auth`, поэтому повторные ошибки от уже мёртвой сессии ничего не делают.
  Признак «ошибка завершает сессию» один: `ApiError::ends_session`. Отдельного флага
  «закончилась» у `Session` нет; `session_ended_signal` выводится из `Auth`.
- **Выход** не подтверждается локально: cookie очищает только сервер. Запрос ограничен
  `util::within` (`REQUEST_TIMEOUT_MS`), кнопка блокируется на время запроса
  (`logout_pending`). Неоднозначная ошибка (нет сети, таймаут, 5xx) оставляет сессию на
  месте и пишет «Выход не выполнен…»; сверка `/api/me` затем либо подтверждает выход,
  либо оставляет заметку.
- **Зонд сессии** (`error` и `session_revoked` у EventSource) устроен как сигнальный
  конвейер. Слушатели только пишут причину (`ProbeCause`) в `Mutable`; `map_future`
  вытесняет зонд, который ещё в полёте, поэтому устаревший ответ `/api/me` не доходит
  до решения. Что значит ответ, решает чистая `auth_flow::decide_probe`
  (`ProbeTransition`), а исполняет единственная `session::apply_probe`. После
  `session_revoked` поток закрыт намеренно и переоткрывается сразу; после `error`
  браузер переподключается сам, и поток заменяется с паузой только если он `CLOSED`.
- **DOM bindings** используют сигнальные свойства (`prop_signal`, `text_signal` и т. п.),
  когда значение может меняться после построения элемента. Снимки `get()` допустимы
  только для намеренно одноразовых значений.

### Порядок чтений `/api/me`

Cookie читают независимо несколько источников: чужое сообщение вкладки, собственный POST,
выход, зонд SSE и восстановление при загрузке. Порядок между ними задаёт `auth_flow::ReadOrder`:
значение с чистыми переходами (`begin`, `admit`, `supersede`). Суждение об ответе
(`judge_cookie_read`: отложить до конца обмена, отбросить как устаревшее или применить) тоже
чистое и судит по *текущему* `Auth`. Состояние хранит единственная ячейка
`state::CookieReads` (`Mutable<ReadOrder>`), в которую записывается готовый результат
перехода. Нумерация и фиксация ответа зонда делаются на границе ввода-вывода
(`sse::ordered_fetch`), поэтому сам конвейер зонда чистый. Правило «мог ли POST сменить
cookie» живёт в `AppState::after_sign_in_post` и `after_logout_post`, а не в обработчиках.

## Загрузка и кеш приложения

- `index.html` отдаётся с `no-store`, поэтому всегда свежий. `finalize-assets.mjs` подставляет в него
  `?v=<хеш всего dist/js>` для `index.js` и вписывает на место `<!--__PRELOAD_LINKS__-->` ссылки
  `modulepreload` (тот же URL с `?v=`) и `preload as=fetch` для `assets/<имя>-<хеш>.wasm`.
  Благодаря этому wasm скачивается параллельно с разбором JS, а не после него.
- nginx (`deploy/nginx/*.template`): `.css`, `.js` и `.wasm` получают
  `public, max-age=31536000, immutable`, `.webp` и `.mp3` (имена без хеша) получают
  `public, max-age=86400`, всё остальное `no-store`. Версия приложения в кеше
  определяется URL: новая сборка меняет `?v=` у `index.js` и хеш в имени wasm. Для wasm
  это работает, только пока имя файла содержит хеш (Rollup по умолчанию: `assets/[name]-[hash][extname]`;
  не переопределять `assetFileNames` без хеша).
- gzip включён для wasm, js, css и svg. JSON API не сжимается намеренно (BREACH: в ответах есть csrf_token).
