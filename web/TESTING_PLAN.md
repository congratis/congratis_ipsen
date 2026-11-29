# План тестов для web (не реализованы)

## 1. Unit (Rust, `cargo test`, чистая логика без DOM) — `src/**` `#[cfg(test)]`
- `route.rs`: `Route::from_url` — `#/`, `#/admin`, `#/admin/`, `#/admin?x=1`, `#invite=TOKEN`, `#invite=` (пусто → Landing), неизвестный путь.
- `views/ornaments.rs`: `ornament_positions` — длина == count, координаты в допустимых границах, детерминированность, count=0/1/20/>20.
- `draft.rs`: `draft_storage_key` — формат ключа, уникальность по subject_id.
- `models.rs`: десериализация DTO (LeaderboardEntry, RealtimeGreeting, CampaignAdminItem, CreatedInvitation…) — полный JSON, отсутствующие опциональные поля, лишние поля.
- `state.rs`: `AppState::new` — значения по умолчанию; `csrf()` — пусто без user, токен при user.
- `api.rs`: разбор тела ошибки (`response_error`) — JSON с message, plain text, пустое тело (вынести чистую функцию).

## 2. WASM-тесты (`wasm-bindgen-test`, headless browser)
- `draft.rs`: persist → restore → clear через localStorage; битое значение.
- `dialog.rs`: фокус-ловушка (Tab/Shift+Tab по краям), Escape, возврат фокуса на триггер.
- `presentation.rs`: переходы индекса, пауза/возобновление, mute/volume (clamp 0..1), выход очищает таймер.
- `realtime/*`: `apply_presence_update` с разными payload; обработка SSE-событий на моках.
- `avatars.rs`: повторный вызов не дублирует предзагрузку.

## 3. Контрактные
- DTO в `models.rs` против `crates/api-types` и реальных ответов сервера (JSON-фикстуры).

## 4. E2E (Playwright, уже есть `tests/e2e`) — регрессия рефакторинга
- Существующие `app.spec.js` и `landing.spec.js` должны проходить без изменений (главный критерий «поведение не изменилось»).
- Добавить: тест на отсутствие console error при старте; flow «приглашение → форма → отправка → лайк»; админ-логин и создание кампании; презентация (старт/пауза/выход); потеря SSE/WebSocket и переподключение.

## 5. Статика / CI
- `cargo fmt --check`, `cargo clippy -- -D warnings`, сборка `wasm32-unknown-unknown` и проверка размера .wasm до/после.
