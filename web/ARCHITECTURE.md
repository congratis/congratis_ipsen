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
├── session.rs              restore_session, reset_session_state, start_session_data,
│                           load_session_data_inner и invitation exchange
├── data.rs                 загрузка/reconciliation данных, likes и sync_keyed
├── realtime/
│   ├── mod.rs              realtime state и общие exports
│   ├── sse.rs              SSE connection и event reconciliation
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

1. `lib.rs::main` создаёт `AppState`, устанавливает dialog keyboard handler и presence
   listener, запускает `watch_routes` и монтирует `render`.
2. Для обычной загрузки `session::restore_session` проверяет cookie через `/api/me`.
   Для URL приглашения восстановление cookie-сессии не запускается параллельно с exchange.
3. После успешной аутентификации `start_session_data` создаёт cancelable task, которая
   выполняет `load_session_data_inner`: при необходимости загружает campaign summary,
   затем greetings и activity, для admin — campaigns, после чего подключает SSE.
4. `reset_session_state` отменяет session task и realtime subscriptions до очистки
   пользовательского состояния. Invitation exchange устанавливает сессию тем же путём
   и запускает загрузку данных в фоне.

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
  SSE reconciliation принадлежит realtime subscription; app-level watchers живут
  столько же, сколько приложение. Не добавлять бесхозные задачи, изменяющие session state.
- **DOM bindings** используют сигнальные свойства (`prop_signal`, `text_signal` и т. п.),
  когда значение может меняться после построения элемента. Снимки `get()` допустимы
  только для намеренно одноразовых значений.
