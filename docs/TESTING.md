# Testing strategy

## Цель

Рефакторинг должен доказывать сохранение поведения, а не только успешную компиляцию. Проверки выбираются по затронутому контексту; полный CI остаётся merge gate.

## Уровни тестирования

### Domain/unit
Проверять чистые правила без RethinkDB и HTTP:
- диапазон размера кампании 1–35;
- точное подтверждение удаления и запрет удаления `legacy-default`;
- формат/валидация секретов;
- допустимые переходы invitation/session;
- правила одной отправки на участника.

### Store/integration (current: RethinkDB; target: PostgreSQL)
До PG4 существующие тесты продолжают проверять текущую RethinkDB реализацию. В PG1–PG5 тестовая инфраструктура переводится на disposable PostgreSQL и каждый перенесённый сценарий проверяется на реальной PostgreSQL instance.

PostgreSQL integration coverage must include:
- campaign isolation для campaigns, invitations, participants, greetings и likes;
- одноразовая активация invitation;
- reissue/revoke только разрешённых приглашений;
- session expiry/revocation cleanup без удаления активных sessions;
- legacy migration идемпотентна и additive;
- delete campaign очищает только относящиеся к ней данные и файлы;
- До PG3: Changefeed корректно публикует изменения.
- PostgreSQL: migrations применяются на пустую БД; constraints/foreign keys; invitation activation + session creation rollback/commit; concurrent duplicate greeting submission; concurrent likes under one voter lock; campaign phase double-advance; transactional outbox never exposes rolled-back writes; dispatcher recovers after restart and missed NOTIFY; campaign delete cascades only within campaign.

### HTTP/API
Проверять:
- status codes и JSON error shape;
- participant/admin authorization;
- CSRF и cookies;
- создание/удаление кампаний и управление приглашениями;
- greeting submit/like/leaderboard;
- health readiness.

### Frontend/WASM/E2E
- WASM compile и Rollup production build;
- invitation flow, session restore, admin login/logout;
- одна отправка, draft restore/clear, avatar validation;
- tree update через SSE без ручного refresh;
- presence через WebSocket;
- keyboard/focus management dialogs;
- авторизованный layout сохраняет Ipsen brand;
- landing page и admin UI соответствуют доступам;
- presentation pause/audio/volume/navigation.

## Merge gate

Перед merge:
1. `cargo fmt --check`;
2. backend compile, tests и Clippy;
3. Store integration tests against the active backend (RethinkDB before PG4; PostgreSQL after PG4);
4. WASM/frontend build и Rollup;
5. Playwright E2E для затронутого UI;
6. production Docker Compose/Nginx config validation и API smoke;
7. Cargo Audit.

Если workflow пропускает frontend checks по path filter, это не означает, что frontend проверен; в таком случае требуется соответствующий frontend run при frontend изменениях. Не вливать PR с failing или in-progress required checks.

## Диагностика падений

При падении CI сохранять конкретный failing job/step и первопричину. Исправлять первопричину, а не ослаблять тест/линтер и не удалять проверку. После исправления запускать новый workflow и ждать завершения всех обязательных jobs.

## Безопасность окружений

До PG4 текущие integration tests используют disposable RethinkDB. После PG4 — disposable PostgreSQL service containers и изолированные database names. Никаких production credentials, production DB mutations, deploy или `docker compose down -v` на production в рамках тестов.
