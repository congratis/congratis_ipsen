# ADR 0002: Постепенное введение Rust workspace

- Статус: принято с оговорками
- Дата: 2026-11-29

## Контекст

Сейчас backend и WASM frontend — отдельные Cargo packages. Предложение вынести API types и domain в crates может улучшить границы, но преждевременное создание множества crates усложнит зависимости и сборку.

## Решение

Не превращать весь backend в workspace одномоментно. Сначала стабилизировать feature modules внутри текущего server crate и определить DTO/domain границы. Workspace и отдельные crates вводить отдельным изолированным PR, если проверены зависимости, CI, Docker build context и SQL/DB-independent domain boundary.

Frontend package остаётся самостоятельным WASM crate. Сборка продолжает использовать Rollup.

## Последствия

- Нет механического перемещения зависимостей без необходимости.
- Существующие binary targets и Docker build остаются совместимыми.
- Отдельный domain crate должен быть чистым от Axum, ReQL и browser APIs.
