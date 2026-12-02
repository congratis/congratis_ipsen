# Архитектура Congratis

## Назначение документа

Документ описывает текущую PostgreSQL-архитектуру и оставшиеся границы постепенного рефакторинга. PostgreSQL 18 через SQLx — единственный storage backend приложения (ADR 0004). Исторические RethinkDB ADR описывают прежнюю реализацию и не являются runtime fallback.

## Продуктовые контексты

- **Campaigns** — изолированная кампания, её название, участники, приглашения и агрегированные статусы.
- **Invitations** — одноразовые секреты, их выпуск, активация, отзыв и повторный выпуск.
- **Participants** — участник кампании и его состояние: активировал приглашение, отправил поздравление, отозван ли доступ.
- **Greetings** — поздравление участника, аватар и реакции/лайки.
- **Authentication** — participant/admin sessions, cookie, CSRF и права доступа.
- **Realtime** — события поздравлений (SSE) и присутствие участников (WebSocket).
- **Administration** — административные сценарии, которые координируют кампании, приглашения и участников; бизнес-правила остаются в соответствующих контекстах.
- **Presentation** — клиентский режим показа поздравлений и аудио.

## Историческая архитектура до PG4

До PG4 backend использовал RethinkDB Store. Этот код удалён в PG4.

Frontend — отдельный Rust crate `congratis-web` (WASM). `web/src/lib.rs` содержит DTO, состояние приложения, API-клиент, маршрутизацию, realtime-клиенты, диалоги и UI. Сборка frontend выполняется Rollup; Dominator и futures-signals отвечают за DOM и реактивное состояние.

## Текущая архитектура после PG4

Backend остаётся одним Rust crate `christmas-greetings`. `AppState` владеет `PgStore`; handlers и services работают с PostgreSQL read models и транзакционными операциями. SQLx pool/configuration и repository находятся в `src/postgres/store.rs`, outbox dispatcher и SSE event mapping — в `src/postgres/outbox.rs`. Versioned migrations находятся в `migrations/`.

PostgreSQL 18 — единственная БД приложения. Greeting writes сохраняют outbox event в той же транзакции; dispatcher использует LISTEN/NOTIFY как wake-up и ordered polling как fallback. SSE остаётся внешним transport-контрактом; WebSocket продолжает обслуживать process-local presence. Production VPS не переключался этим PR и требует отдельного разрешения.

## Целевые слои

1. **Transport/API** — Axum routes, извлечение HTTP-данных, status codes и сериализация.
2. **Feature services** — сценарии конкретного контекста и координация операций.
3. **Domain rules** — инварианты и чистые проверки, не зависящие от Axum, SQLx/PostgreSQL или браузера.
4. **Storage** — SQLx queries, relational constraints, explicit transactions and row locking.
5. **Realtime delivery** — публикация и доставка событий; не содержит правил кампаний или авторизации.
6. **Frontend features** — состояние и UI по пользовательским сценариям; общий API-клиент, компоненты и dialog utilities — в shared.

## Правила зависимостей

- HTTP handlers вызывают feature services, а не строят SQL queries.
- Feature services используют `PgStore`; repository не зависит от Axum и frontend.
- Domain types/rules не зависят от Axum, SQLx, PostgreSQL, Dominator или Web APIs.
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
    infrastructure/       # PostgreSQL pool/bootstrap and filesystem adapters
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
src/postgres.rs             # SQLx PgPool, configuration, migrations and schema verification
src/postgres/
  store.rs                 # campaign/invitation/session/greeting/like repository
  outbox.rs                # durable event writes, dispatch reads and SSE mapping
migrations/                # versioned SQL migrations, outside app module tree
web/src/
  shared/{api,components,dialogs,media,utils}/
  features/{auth,tree,submission,presentation,realtime,admin}/
```

Структура вводится по одному контексту за PR. До стабилизации модулей backend остаётся одним crate. Cargo workspace и отдельные crates рассматриваются отдельно и не являются условием первого этапа.

## Целевая модель PostgreSQL

Подробная схема и транзакционные границы описаны в [ADR 0004](adr/0004-postgresql-storage.md). Ключевые правила:

- `campaigns` хранит lifecycle `status` отдельно от campaign `phase`.
- `invitations` задаёт campaign-scoped slot; участник — это invitation slot, отдельная participants table не нужна.
- `greetings` отделена от invitation и имеет composite PK/FK `(campaign_id, slot_number)`.
- `auth_sessions` ссылается на campaign slot для participant role; admin sessions не имеют campaign scope.
- `greeting_likes` имеет composite uniqueness и campaign-scoped foreign keys.
- `event_outbox` фиксируется в той же транзакции, что и бизнес-изменение.
- Все schema changes выполняются versioned SQL migrations, не startup DDL.

## Инварианты, которые нельзя менять случайно

- Изоляция данных между кампаниями, включая legacy campaign `legacy-default`.
- Приглашение одноразовое; raw token не хранится в БД и показывается только при выпуске.
- Session cookie и CSRF cookie, их имена/атрибуты, формат секретов, TTL и хеширование совместимы.
- Одна отправка поздравления на участника.
- Удаление legacy campaign запрещено; удаление именованной кампании требует точного подтверждения имени.
- SSE и WebSocket остаются реактивными каналами; PostgreSQL outbox + LISTEN/NOTIFY заменили Changefeeds, а browser reconnect по-прежнему сверяет API snapshot.
- Presence остаётся process-local для одной app replica; не записывать каждый heartbeat в PostgreSQL.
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
