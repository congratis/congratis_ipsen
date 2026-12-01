# Карта модулей и сущностей

Это карта ответственности для рефакторинга. Указанные пути под `src/features` и `web/src/features` — целевые; текущая реализация частично сосредоточена в `src/main.rs` и `web/src/lib.rs`.

## Backend: сущности и владельцы

| Контекст | Сущности и DTO | Сценарии / операции | Целевой модуль |
|---|---|---|---|
| Auth | `AuthSession`, `ParticipantExchange`, `AdminLogin`, `MeResponse` | обмен invitation на сессию, login, me, logout, revoke, prune | `features/auth` |
| Campaigns | `CampaignSummary`, `CampaignAdminItem`, `CreateCampaign`, `CreateNamedCampaign`, `DeleteCampaign` | create/list/summary/delete, campaign counts, legacy protection | `features/campaigns` |
| Invitations | `CreatedInvitation`, `AddCampaignInvitations`, invitation record/status | issue, activate, add, reissue, revoke | `features/invitations` |
| Greetings | `Greeting`, `SubmitGreeting`, greeting record | list, submit, one-submission rule, avatar association | `features/greetings` |
| Likes | like response/record | toggle like, per-campaign aggregation | `features/greetings/likes` либо отдельный greetings submodule |
| Leaderboard | `LeaderboardEntry` | aggregate/sort/limit | `features/leaderboard` |
| Participants | `Participant` / participant admin view | list, activated/submitted/revoked, online/filling projection | `features/participants` |
| Presence | `PresenceRecord`, `PresenceUpdate` | connect/disconnect/activity, online/filling state | `features/presence` |
| Events | `GreetingEvent` | subscribe/publish SSE changes | `features/events` |
| Admin | request/response composition | admin-only orchestration and routes | `features/admin` |
| Health | health response | DB readiness/ping | `features/health` |

### Текущие backend сущности

В `src/main.rs`: `AppState`, `Greeting`, `LeaderboardEntry`, `CampaignSummary`, `ParticipantExchange`, `AdminLogin`, `CreateCampaign`, `CreateNamedCampaign`, `AddCampaignInvitations`, `DeleteCampaign`, `CampaignAdminItem`, `CreateCampaignResponse`, `CreatedInvitation`, `SubmitGreeting`, `ApiMessage`, `MeResponse`, `ApiErrorKind`, `ApiError`, `PresenceRecord`, `PresenceUpdate`.

Текущие группы handlers: auth (`participant_exchange`, `admin_login`, `me`, `logout`); campaigns/admin (`campaign_summary`, `admin_list_campaigns`, `admin_create_campaign`, `admin_create_named_campaign`, `admin_delete_campaign`); invitations (add/reissue/revoke); greetings/likes/leaderboard; participants; presence/WebSocket; SSE events; health.

### Store: границы данных

Текущий `src/store/mod.rs` и внутренние `src/store/*.rs` содержат RethinkDB connection/bootstrap, startup collection/index creation, legacy campaign assignment и document operations. Целевая реализация сохраняет фасад `Store`, но использует SQLx/PostgreSQL. Целевое разбиение:

- `connection.rs` — PostgreSQL config and bounded SQLx `PgPool`;
- `migrations/` — versioned SQL schema migrations, отдельно от обычного app startup;
- `auth_sessions.rs` — auth session CRUD, revoke и cleanup;
- `campaigns.rs` — campaign CRUD и агрегаты;
- `invitations.rs` — token lookup/activation/reissue/revoke;
- `participants.rs` — participant projections и campaign-scoped listing;
- `greetings.rs` — greeting CRUD/list/submit;
- `likes.rs` — like records и aggregation;
- `avatars.rs` — avatar metadata/files lifecycle;
- `outbox.rs` — transactional outbox writes, ordered dispatch reads and event mapping;
- `realtime.rs` — process-local fan-out to SSE/WebSocket connections; PostgreSQL LISTEN/NOTIFY only wakes the outbox dispatcher.

Публичный фасад `Store` сохраняется на этапе миграции, чтобы handlers/services не зависели от конкретного driver. Не вводить generic Repository trait или отдельный storage crate без конкретной пользы. Target relational mapping: `campaigns`, `invitations`, `greetings`, `auth_sessions`, `greeting_likes`, `event_outbox`; participant identity is a campaign invitation slot, not a separate table. См. [ADR 0004](adr/0004-postgresql-storage.md).

## Frontend: сущности и владельцы

| Контекст | Сущности / состояние | Ответственность | Целевой модуль |
|---|---|---|---|
| Auth | `User`, `Route`, invitation token | restore/exchange session, login/logout, route guard | `features/auth` |
| Tree | `Greeting`, selected ornament, campaign counts | tree layout, ornament selection, greeting loading | `features/tree` |
| Submission | name, message, avatar, draft | validation, local draft, submit lifecycle | `features/submission` |
| Presentation | slideshow index/pause/audio/volume | presentation lifecycle and soundtrack | `features/presentation` |
| Realtime | `EventSourceConnection`, `PresenceConnection` | SSE/WS connect, disconnect, decode and dispatch | `features/realtime` |
| Admin | campaign and participant state | admin campaigns, invitation management, participant views | `features/admin` |
| Shared API | request/response/error helpers | common HTTP transport | `shared/api` |
| Shared UI | fields, brand, avatar, dialogs | reusable UI primitives and accessibility | `shared/components`, `shared/dialogs` |

### Правило владения

Состояние должно принадлежать feature, которая определяет его жизненный цикл. Shared содержит только действительно переиспользуемые механизмы. Например, `participants_grid` должен иметь одну реализацию; admin campaign screen может её композировать. `ipsen_brand` не удаляется из авторизованного layout в ходе переноса компонентов.

## Порядок миграции

1. Документировать контракты и границы (этот этап).
2. Ввести workspace/domain/API DTO только после проверки текущих зависимостей и совместимости.
3. Разделить bootstrap/shared, затем переносить backend features в порядке auth → campaigns → invitations → greetings → leaderboard → participants → realtime/admin.
4. Разделить Store на внутренние модули без смены публичного фасада.
5. Переносить frontend shared и features небольшими PR, сохраняя Rollup и Dominator.
6. Перегруппировать тесты только после стабилизации модулей.
