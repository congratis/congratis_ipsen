# Архитектура Congratis

## Назначение документа

Документ описывает фактическую архитектуру приложения и целевые границы постепенного рефакторинга. Целевая структура не означает, что соответствующие модули уже существуют. Рефакторинг выполняется небольшими совместимыми изменениями без одновременной смены стека.

## Продуктовые контексты

- **Campaigns** — изолированная кампания, её название, участники, приглашения и агрегированные статусы.
- **Invitations** — одноразовые секреты, их выпуск, активация, отзыв и повторный выпуск.
- **Participants** — участник кампании и его состояние: активировал приглашение, отправил поздравление, отозван ли доступ.
- **Greetings** — поздравление участника, аватар и реакции/лайки.
- **Authentication** — participant/admin sessions, cookie, CSRF и права доступа.
- **Realtime** — события поздравлений (SSE) и присутствие участников (WebSocket).
- **Administration** — административные сценарии, которые координируют кампании, приглашения и участников; бизнес-правила остаются в соответствующих контекстах.
- **Presentation** — клиентский режим показа поздравлений и аудио.

## Фактическая архитектура на момент начала рефакторинга

Backend — один Rust crate `christmas-greetings`: HTTP handlers, DTO, auth helpers, realtime handlers и bootstrap находятся преимущественно в `src/main.rs`. RethinkDB доступен через `christmas_greetings::store::{Store, AuthSession, GreetingEvent}`; реализация хранения находится в `src/store.rs`.

Frontend — отдельный Rust crate `congratis-web` (WASM). `web/src/lib.rs` содержит DTO, состояние приложения, API-клиент, маршрутизацию, realtime-клиенты, диалоги и UI. Сборка frontend выполняется Rollup; Dominator и futures-signals отвечают за DOM и реактивное состояние.

RethinkDB — основное хранилище. SSE доставляет события поздравлений; WebSocket обслуживает presence. Эти механизмы являются частью функционального контракта, а не временной оптимизацией.

## Целевые слои

1. **Transport/API** — Axum routes, извлечение HTTP-данных, status codes и сериализация.
2. **Feature services** — сценарии конкретного контекста и координация операций.
3. **Domain rules** — инварианты и чистые проверки, не зависящие от Axum, RethinkDB или браузера.
4. **Storage** — запросы и преобразование документов RethinkDB.
5. **Realtime delivery** — публикация и доставка событий; не содержит правил кампаний или авторизации.
6. **Frontend features** — состояние и UI по пользовательским сценариям; общий API-клиент, компоненты и dialog utilities — в shared.

## Правила зависимостей

- HTTP handlers вызывают feature services, а не строят сложные ReQL-запросы.
- Feature services используют Store; Store не зависит от Axum и frontend.
- Domain types/rules не зависят от Axum, ReQL, Dominator или Web APIs.
- API DTO — транспортные контракты; не смешивать их автоматически с документами БД.
- Realtime transport передаёт типизированные события, но не становится источником бизнес-правил.
- Admin — композиционный слой, не второй владелец кампаний/приглашений/участников.
- Не вводить Repository trait или отдельный storage crate без конкретного второго backend/проверяемой пользы.

## Целевая структура (эволюционная)

```text
src/
  main.rs                 # конфигурация, tracing, запуск
  app.rs                  # Router, AppState, wiring
  config.rs               # env и настройки
  shared/
    auth/                 # middleware, session extraction, cookies, CSRF
    errors/               # единый HTTP error mapping
    realtime/             # каналы и общие realtime-типы
    infrastructure/       # RethinkDB bootstrap и файловые адаптеры
  features/
    health/
    auth/
    campaigns/
    invitations/
    greetings/
    leaderboard/
    participants/
    presence/
    events/
    admin/
src/store/
  connection.rs
  schema.rs
  auth_sessions.rs
  campaigns.rs
  invitations.rs
  participants.rs
  greetings.rs
  likes.rs
  avatars.rs
  realtime.rs
web/src/
  shared/{api,components,dialogs,media,utils}/
  features/{auth,tree,submission,presentation,realtime,admin}/
```

Структура вводится по одному контексту за PR. До стабилизации модулей backend остаётся одним crate. Cargo workspace и отдельные crates рассматриваются отдельно и не являются условием первого этапа.

## Инварианты, которые нельзя менять случайно

- Изоляция данных между кампаниями, включая legacy campaign `legacy-default`.
- Приглашение одноразовое; raw token не хранится в БД и показывается только при выпуске.
- Session cookie и CSRF cookie, их имена/атрибуты, формат секретов, TTL и хеширование совместимы.
- Одна отправка поздравления на участника.
- Удаление legacy campaign запрещено; удаление именованной кампании требует точного подтверждения имени.
- SSE и WebSocket остаются реактивными каналами; heartbeat не подменяет Changefeeds/Streams.
- Frontend остаётся Rust/WASM + Dominator + Rollup. Не переходить на Trunk.
- Логотип Ipsen сохраняется на авторизованных страницах. Изменения landing page не должны менять авторизованный layout.
- Никаких production deploy или destructive DB operations в рамках рефакторинга без отдельного разрешения.

## Стратегия изменений

Каждый PR должен:
1. переносить один ограниченный набор сущностей;
2. сохранять API и пользовательское поведение;
3. не смешивать переименование, форматирование всего файла и изменение логики;
4. добавлять/сохранять тесты на инварианты;
5. проходить релевантные CI checks до merge;
6. явно описывать несовместимости (в норме их нет).
