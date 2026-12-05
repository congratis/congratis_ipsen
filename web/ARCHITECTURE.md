# congratis-web: структура модулей

```
src/
├── lib.rs                      точка входа (#[wasm_bindgen(start)] main) + объявление модулей
├── prelude.rs                  внешние зависимости (dominator, web_sys, serde…) одним местом
├── app.rs                      render / Screen / watch_routes: выбор экрана и маршрутизация
├── route.rs                    Route + разбор hash-URL
├── state.rs                    AppState, Remote<T>, ActiveDialog, типы соединений
├── models.rs                   DTO и реактивные модели строк (*ItemState с Mutable-полями)
├── api.rs                      HTTP-клиент: запросы, разбор ошибок, get/post/delete_json
├── session.rs                  restore_session, reset_session_state, start_session_data, приглашения
├── data.rs                     загрузчики (greetings, participants, campaigns, links), лайки, sync_keyed
├── avatars.rs                  предзагрузка аватарок
├── draft.rs                    черновики поздравлений в localStorage
├── dialog.rs                   фокус-ловушка, возврат фокуса, клавиатура в <dialog>
├── presentation.rs             режим презентации: слайды, таймеры, музыка
├── browser.rs                  мелкие браузерные операции: буфер обмена, скачивание, bind(input)
├── icons.rs                    inline SVG-иконки
├── util.rs                     trace, уведомления (set_note), TaskScope / spawn_cancelable
├── realtime/
│   ├── mod.rs                  владение подписками и состоянием соединений
│   ├── sse.rs                  Server-Sent Events + конвейер сверки (spawn_reconciler)
│   └── presence.rs             WebSocket-присутствие (online_count)
├── styles/                     стили, вшитые в код: engine, tokens, global, parts
└── views/
    ├── components.rs           переиспользуемые компоненты (field, ipsen_brand, avatar_dom)
    ├── ornaments.rs            раскладка игрушек на ёлке
    ├── landing.rs              лендинг и экран загрузки
    ├── submission_form.rs      форма отправки поздравления
    ├── admin/                  админка
    │   ├── login, screen, header, sidebar
    │   ├── campaigns, detail, phase_panel
    │   ├── participants, links_page, links_dialog
    │   └── feedback            пустые состояния и уведомления
    └── participant/            экран участника
        ├── mod                 participant_tree: сайдбар, сцена, диалоги
        ├── scene, hero, hello, toolbar, progress, cta
        ├── writing, voting, feed, activity
        ├── greeting_dialog     диалог поздравления с навигацией
        └── presentation/       полноэкранная презентация: mod, slide, controls, leaderboard
```

Зависимости направлены вниз: `views → realtime/presentation/dialog → data/session/api → state/models/route`.
`views` не импортируются из слоёв ниже. Видимость: `pub(crate)` только у того, что реально используется
в других модулях.

## Реактивные соглашения

- **Списки** (`greetings`, `campaigns`, `campaign_participants`) хранятся как `MutableVec` строк с
  `Mutable`-полями и обновляются только через `data::sync_keyed`: наружу уходят diff'ы
  insert/move/remove, DOM-поддеревья строк переживают refresh. Живые поля (online, filling)
  сохраняются тем, что `update` их не трогает.
- **Корневой рендер** сравнивает `Screen` через `dedupe_cloned`: смена URL или повторная эмиссия
  сигнала внутри одного экрана приложение не пересобирает. Логика выбора экрана — чистая
  `screen_for`, она покрыта тестами.
- **Фоновые задачи всегда имеют владельца** (`util::TaskScope`): `session_tasks` отменяются в
  `reset_session_state`, `app_tasks` живут всё время приложения, конвейер сверки SSE принадлежит
  `Subscription` и отменяется вместе с соединением. Голый `spawn_local` допустим только там, где
  задача сама вызывает `reset_session_state` (выход, обмен приглашения) или не трогает состояние сессии.
- **Привязки к DOM** делаются сигналами (`prop_signal`, `text_signal`, …), а не снимками `get()`.
