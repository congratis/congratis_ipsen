# ADR 0003: RethinkDB и фасад Store

- Статус: Superseded by [ADR 0004 — PostgreSQL storage](0004-postgresql-storage.md)
- Дата: 2026-11-29

## Контекст

Приложение использует RethinkDB для постоянных данных и Changefeeds для реактивных обновлений. Текущий `src/store.rs` совмещает соединение, schema setup/migrations и операции над разными сущностями.

## Решение

Историческое решение сохраняло RethinkDB и публичный фасад `Store`. Выбор PostgreSQL в ADR 0004 supersedes storage-engine decision. Эволюционная рекомендация сохраняется: оставить фасад `Store` и разделять внутреннюю реализацию по bounded contexts, не вводя generic repository abstraction без проверяемой необходимости.

Не вводить Repository trait или новый storage crate до появления второго реального backend либо конкретной потребности в тестируемой абстракции.

RethinkDB Changefeeds остаются только до PG4 cutover. Целевой realtime механизм — transactional outbox + PostgreSQL LISTEN/NOTIFY wake-up; SSE и WebSocket остаются транспортами на границе приложения.

## Последствия

- Перемещение storage-кода не требует менять handlers и frontend.
- Campaign scoping и legacy migration остаются обязательными integration-test invariants.
- Любая schema/data migration рассматривается отдельно и требует собственного плана отката.


> Этот ADR сохранён как историческое решение. Целевая схема, транзакции, realtime и runtime ownership описаны в ADR 0004.
