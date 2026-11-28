# ADR 0003: RethinkDB и фасад Store

- Статус: принято
- Дата: 2026-11-29

## Контекст

Приложение использует RethinkDB для постоянных данных и Changefeeds для реактивных обновлений. Текущий `src/store.rs` совмещает соединение, schema setup/migrations и операции над разными сущностями.

## Решение

Сохранить RethinkDB и публичный фасад `Store`. Разделять реализацию по внутренним модулям (sessions, campaigns, invitations, participants, greetings, likes, avatars, realtime), не меняя таблицы/индексы и семантику запросов только ради реорганизации.

Не вводить Repository trait или новый storage crate до появления второго реального backend либо конкретной потребности в тестируемой абстракции.

Changefeeds остаются механизмом realtime событий; SSE и WebSocket остаются транспортами на границе приложения.

## Последствия

- Перемещение storage-кода не требует менять handlers и frontend.
- Campaign scoping и legacy migration остаются обязательными integration-test invariants.
- Любая schema/data migration рассматривается отдельно и требует собственного плана отката.
