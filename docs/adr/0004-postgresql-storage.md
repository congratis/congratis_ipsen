# ADR 0004: PostgreSQL как единственное постоянное хранилище

- **Статус:** Accepted
- **Дата:** 2026-12-02
- **Область:** Storage, Campaigns, Invitations, Authentication, Greetings, Likes, Realtime, Operations
- **Supersedes:** storage-engine decisions in ADR 0003 and the RethinkDB target decisions in `docs/ADR-RETHINKDB-REALTIME.md`
- **Related:** ADR 0001 (campaign phases), ADR 0002 (Rust workspace)

## Implementation status

> **Implementation status (2026-12-02, PG4 branch):** application `AppState`, handlers, services and background realtime dispatch now use PostgreSQL/`PgStore`; the RethinkDB driver, Store, changefeed, binaries and integration tests have been removed from the application repository. The production VPS has not been switched or modified. There is no data copy or dual-write; live deployment remains separately authorized.

## 1. Контекст и фактическая инвентаризация

Текущая реализация на `main` использует RethinkDB 2.4.4 через закреплённый Rust driver `reql = 0.11.2`. Публичный фасад `christmas_greetings::store::Store` находится в `src/store/`; он владеет соединением, инициализацией схемы, legacy-assignment и CRUD.

### 1.1 Коллекции и ключи RethinkDB

| Collection | Primary key / indexes | Фактическое содержимое и назначение |
|---|---|---|
| `campaigns` | `id` (string PK) | `name`, `status=active/deleting`, timestamps, deletion avatar snapshot |
| `ornaments` | numeric PK для legacy-default; string `{campaign_id}:{slot}` для именованных кампаний; secondary `token_hash` и `campaign_id` | Смешивает invitation, participant slot и greeting: token hash, activated/revoked/used flags, display name, surname/first name, avatar filename, message, timestamps |
| `auth_sessions` | `id` (SHA-256 digest of session secret) | subject, role, campaign scope, CSRF digest, created/expiry timestamps, revoked flag |
| `greeting_likes` | deterministic string `{campaign}:{target}:{voter}` | campaign, target slot, voter slot, created timestamp |

У `ornaments.token_hash` сейчас обычный secondary index RethinkDB, а не уникальное ограничение. Код предотвращает дубликаты предварительной проверкой, но сама БД не гарантирует глобальную уникальность hash. В PostgreSQL это должно стать настоящим `UNIQUE` constraint.

Других постоянных коллекций не обнаружено. Presence не хранится в RethinkDB: он находится в process-local `HashMap` под `Mutex`; события WebSocket передаются через Tokio broadcast. Файлы аватаров хранятся в файловой системе (`AVATAR_DIR`), БД содержит только имя файла. Администратор не хранится в БД: username и Argon2 password hash поступают из environment.

### 1.2 Индексы и startup behavior

- `ornaments`: primary key, secondary index `token_hash`, secondary index `campaign_id`.
- `campaigns`, `auth_sessions`, `greeting_likes`: используются primary keys; отдельные secondary indexes не создаются.
- `Store::initialize` создаёт database/collections/indexes при старте и ждёт готовности двух secondary indexes.
- Expired/revoked auth sessions удаляются периодической cleanup-задачей; приложение запускает её раз в час, а просроченная сессия дополнительно отклоняется при аутентификации.
- Startup также выполняет additive legacy migration: присваивает старым invitations campaign `legacy-default`, связывает подходящие participant sessions и проверяет ссылки.
- Отдельные CLI/probe/reset binaries и CI service зависят от RethinkDB.

PostgreSQL schema не должна создаваться произвольным DDL при каждом старте приложения. Схема управляется упорядоченными versioned SQL migrations; приложение проверяет совместимость версии схемы и завершается с понятной ошибкой при несовместимом состоянии.

### 1.3 Текущие операции и атомарность

- Создание именованной кампании и выпуск её invitation slots сейчас выполняются отдельными storage-вызовами; при ошибке сервис пытается удалить частично созданную кампанию.
- Invitation activation и создание auth session выполняются раздельно; при ошибке создания session код пытается откатить activation.
- Greeting submission — conditional atomic update одного `ornaments` document; avatar file предварительно записывается на диск и удаляется при неуспешном claim.
- Like toggle — отдельные read/insert/delete операции по deterministic key; уникальность пары обеспечивается primary key, но бюджет голосующего не сериализован.
- Campaign deletion — retryable многошаговый процесс: mark deleting, сохранить avatar filename snapshot, удалить ornaments/likes/participant sessions, удалить файлы и затем удалить campaign.
- RethinkDB Changefeed читается отдельной долгоживущей сессией; далее события проходят через process-local Tokio broadcast к SSE. Feed переподключается с backoff.
- При SSE reconnect браузер загружает snapshot из API; Changefeed не является durable browser event log.
- Presence process-local: WebSocket ping каждые 20 секунд, pong timeout 45 секунд, состояние `filling` истекает через 30 секунд.

## 2. Решение

### 2.1 Целевая СУБД и версия

Использовать **PostgreSQL 18.x** как единственную постоянную БД Congratis и SQLx как Rust database toolkit.

PostgreSQL 18 выбран как зрелая поддерживаемая major-версия с исправлениями и security updates до ноября 2030 года. PostgreSQL 19 вышел 19 ноября 2026 года; не берём только что выпущенную major-версию как production baseline до отдельной оценки после первых minor releases. Всегда использовать актуальный minor release выбранной major-ветки. См. [PostgreSQL versioning policy](https://www.postgresql.org/support/versioning/) и [PostgreSQL 19 release announcement](https://www.postgresql.org/about/news/postgresql-19-released-3449/).

RethinkDB остаётся текущей БД до PG4. После cutover RethinkDB полностью удаляется из runtime, CI и deployment configuration. Не оставлять dual-write, shadow database или fallback backend.

### 2.2 Целевая реляционная модель

Таблицы ниже — логическая схема для PG1/PG2. Точные типы/имена столбцов фиксируются SQL migrations, но перечисленные ключи и инварианты обязательны.

| Table | Основные поля | Ключи и ограничения |
|---|---|---|
| `campaigns` | `id`, `name`, `status`, `phase`, `created_at`, `updated_at`, `deletion_avatar_filenames` | PK `id`; name 1–100 chars; status `active/deleting`; phase `writing/voting/presentation`, default `writing` |
| `invitations` | `campaign_id`, `slot_number`, `token_hash`, `created_at`, `activated_at`, `revoked_at`, `deactivated_at` | Composite PK `(campaign_id, slot_number)`; FK campaign; slot 1–35; globally UNIQUE token hash |
| `greetings` | `campaign_id`, `slot_number`, `surname`, `first_name`, `message`, `avatar_filename`, `submitted_at` | Composite PK and FK `(campaign_id, slot_number)` to invitation; one greeting per slot |
| `auth_sessions` | `id`, `role`, `admin_subject`, `campaign_id`, `participant_number`, `csrf_hash`, `created_at`, `expires_at`, `revoked_at` | PK `id`; role check; participant session references its campaign slot; admin session has no campaign/participant scope |
| `greeting_likes` | `campaign_id`, `target_number`, `voter_number`, `created_at` | PK `(campaign_id, target_number, voter_number)`; FK voter to invitation slot and target to greeting; CHECK target != voter |
| `event_outbox` | `id`, nullable `campaign_id`, `event_type`, `payload`, `created_at`, `dispatched_at` | Generated PK; campaign FK uses `ON DELETE SET NULL` so pending events survive campaign deletion; JSONB payload; pending rows indexed by `id` where `dispatched_at IS NULL` |

A participant is a campaign invitation slot, not a separately persisted user account. The greeting row represents the submitted greeting and participant profile fields. Do not add a separate `participants` table unless a concrete product requirement appears.

Invitation state is represented by timestamps rather than a loosely synchronized set of booleans: `activated_at`, `revoked_at`, and `deactivated_at`; submission is derived from the existence of a greeting. Keep manual revoke distinct from phase deactivation. Reissue replaces the token hash only while the slot is eligible and has not been activated/submitted.

Use `timestamptz` in UTC for database timestamps. Existing HTTP DTOs may continue exposing Unix seconds to preserve API compatibility. Store only SHA-256 digests of invitation/session/CSRF secrets; never store raw secrets. Store avatar files outside PostgreSQL and persist only generated safe filenames.

### 2.3 Constraints and indexes

- `invitations.token_hash` is globally unique; token hashes are fixed-format SHA-256 hex digests.
- Composite primary/foreign keys always include `campaign_id`; no query may join slots, greetings, likes or sessions by slot number alone.
- `slot_number` is constrained to 1–35.
- A greeting is unique per campaign slot.
- A like is unique per campaign/target/voter pair; self-like is rejected by a CHECK constraint as well as domain validation.
- Index invitation token hash (unique), session expiry for active sessions, revoked sessions (`revoked_at IS NOT NULL`), participant sessions by `(campaign_id, participant_number)`, likes by `(campaign_id, voter_number)`, outbox dispatch order, and outbox rows by `campaign_id` for deletion. Session cleanup uses two deletes: revoked rows where `revoked_at IS NOT NULL`, then expired active rows where `revoked_at IS NULL AND expires_at <= now()`; each predicate matches its partial index. Invitation deactivation cannot precede activation when both timestamps are present. PostgreSQL does not auto-index referencing FK columns; add indexes for those cascade/set-null paths. Add other indexes only after query-plan evidence.
- Do not enable RLS in the first migration: campaign scoping remains explicit in service queries and composite constraints. Revisit only if database access becomes shared with untrusted clients or multiple independently authorized services.

### 2.4 Transaction boundaries

The following state changes must be one PostgreSQL transaction each:

1. **Create campaign:** insert campaign and all initial invitation slots atomically.
2. **Add/reissue/revoke invitations:** validate campaign status/phase and mutate eligible slots atomically; bulk creation is all-or-nothing.
3. **Invitation exchange:** conditionally activate the invitation and insert the participant auth session in one transaction. This removes the current compensating activation rollback.
4. **Greeting submission:** verify active campaign/phase and eligible invitation, insert the unique greeting and update any invitation state in one transaction. Concurrent duplicate submissions must result in exactly one success.
5. **Like mutation:** unique pair constraint makes repeated PUT idempotent. For a voter budget, lock the voter slot row with `SELECT ... FOR UPDATE`, count existing likes and insert/delete inside the same transaction. Campaign phase freezes the author set before voting, so the cap is stable.
6. **Campaign phase advance:** lock the campaign row with `SELECT ... FOR UPDATE`; compare `expected_phase`, validate transition and preconditions, update phase, deactivate unsubmitted invitations, revoke their sessions, and insert `phase_changed` outbox event in one transaction. A concurrent second advance observes the new phase and returns `PHASE_MISMATCH`. No RethinkDB CAS or separate transition reconciler is needed for these relational writes.
7. **Campaign deletion:** transactionally mark `deleting` and persist the avatar filename snapshot; delete filesystem assets idempotently outside the DB transaction; then delete campaign in a second transaction with FK cascades. Keep deletion retryable because filesystem operations cannot join a SQL transaction. Pending outbox events must survive campaign deletion: `event_outbox.campaign_id` uses `ON DELETE SET NULL`, while the immutable event payload retains the original campaign ID so the dispatcher can still deliver the committed event.

Use explicit row locks/conditional updates and unique constraints for race-sensitive operations. For campaign-scoped writes, use a consistent lock order: lock the campaign row first (`FOR SHARE` for ordinary phase-gated operations; `FOR UPDATE` for phase advance/deletion), then lock the invitation/voter slot row when needed. This makes in-flight submissions/likes finish before a phase advance and avoids inconsistent lock ordering. Do not rely on read-then-write checks without a database constraint or lock.

### 2.5 Realtime delivery

- Replace RethinkDB Changefeeds with a transactional outbox.
- Insert the outbox row in the same transaction as the state change it describes. A rolled-back business change must not produce an event.
- PostgreSQL `LISTEN/NOTIFY` is only a low-latency wake-up signal. One dispatcher in the initial single-app-instance deployment polls pending outbox rows (`dispatched_at IS NULL`) in ID order, so a missed notification or a lower-ID transaction committing later cannot be skipped by a monotonic cursor.
- The dispatcher broadcasts the event to local SSE subscribers and marks the row dispatched. A crash between broadcast and marking may cause a duplicate; include the outbox ID as event ID and make delivery idempotent. Never mark dispatched before the broadcast.
- Browser contract remains snapshot-based: on initial load and reconnect, fetch the authoritative API snapshot. Outbox delivery is durable between DB commit and process dispatch, not a browser replay log.
- Keep event payloads campaign-scoped and privacy-safe. Never publish invitation tokens, session secrets, CSRF hashes or like-voter identities.
- One application replica is the supported topology during this migration. If multiple replicas become necessary, design per-instance fan-out/consumer state or add a broker as a separate ADR; do not assume one global `dispatched_at` flag fans out to every replica. Do not add Redis for the initial single-app-instance deployment.

### 2.6 Presence

Presence is transient connection state, not durable business data. Keep the current process-local in-memory presence map and WebSocket transport for the initial single application replica. Preserve connection counts, 30-second filling activity expiry, 20-second ping and 45-second pong timeout unless separately changed.

Do not write every heartbeat to PostgreSQL. If/when multiple app replicas are required, introduce a separately designed shared presence/connection registry with expiry and cross-instance fan-out; do not assume process-local state is globally accurate. Redis is not part of this migration by default.

### 2.7 Migrations and runtime

- Versioned SQL migrations are the only schema-change mechanism. Do not create/alter tables implicitly in `Store::connect`.
- Use SQLx migrations and a checked query strategy; use offline metadata in CI if compile-time query macros are selected.
- Run migrations as an explicit deployment/startup step with a single migration owner/lock. Application startup verifies connectivity and expected schema version, then builds a bounded `PgPool`.
- Use separate app credentials from the database owner/migration role; least privilege for runtime.
- Keep `DATABASE_URL`/credentials in environment or secret management; never commit secrets.
- Health readiness checks PostgreSQL connectivity and schema compatibility, not merely TCP availability.

## 3. Consequences

- Multi-row business invariants become ACID transactions instead of retryable cross-document cleanup.
- Campaign isolation and one-time invitation behavior are enforced by relational keys and constraints.
- The storage facade can remain stable while its internal implementation moves from ReQL to SQLx; no generic repository abstraction or separate storage crate is required solely for this migration.
- Realtime needs an explicit single-instance outbox dispatcher, but no additional message broker for the initial deployment.
- Avatar files remain a separate filesystem resource; campaign deletion remains a two-phase, retryable operation around the non-transactional filesystem.
- There is no RethinkDB-to-PostgreSQL data copy. Start PostgreSQL with an empty schema; the application creates fresh campaigns using the existing product flows. This does not authorize touching production services or volumes.
- ADR 0001 phase semantics remain valid; its RethinkDB-specific CAS/transition-marker mechanism is superseded by the PostgreSQL row-lock + transaction + outbox protocol in this ADR.

## 4. PG0 acceptance

- [x] All current RethinkDB collections, keys/indexes, startup behavior and storage operations are inventoried.
- [x] Target relational entities, constraints, transaction boundaries and realtime model are documented.
- [x] Presence and avatar filesystem boundaries are explicitly decided.
- [x] PostgreSQL major baseline and migration ownership are recorded.
- [x] No application code, runtime configuration, production service or persistent data was changed.
