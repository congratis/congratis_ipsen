# Congratis

Интерактивная новогодняя кампания: организатор создаёт ёлку, выпускает персональные одноразовые приглашения, участники публикуют поздравления, а команда смотрит их в общей презентации.

## Возможности

- Несколько изолированных кампаний на 1–35 участников.
- Персональные одноразовые ссылки и сессии с HttpOnly cookie и CSRF-защитой.
- Одно поздравление на участника; повторная отправка блокируется backend.
- Динамическая ёлка, прогресс и realtime-события через SSE.
- Презентация поздравлений, музыка и админ-панель.
- Создание кампаний, добавление приглашений, перевыпуск и отзыв ссылок.
- Удаление кампании с подтверждением точного названия; системная legacy-default защищена.

## Стек

- Backend: Rust, Axum, Tokio.
- Frontend: Rust, Dominator, WebAssembly, Rollup.
- Database: PostgreSQL 18, SQLx migrations and bounded connection pool.
- Realtime: transactional outbox, PostgreSQL LISTEN/NOTIFY with ordered polling fallback, SSE.
- Deployment: Docker Compose, Nginx 1.30.8, GlobalSign TLS in production.
- Browser tests: Playwright.

## Локальный запуск

1. Скопируйте `.env.example` в `.env`.
2. Задайте собственный `POSTGRES_PASSWORD` и такой же пароль в `DATABASE_URL`. Специальные символы пароля URL-encode в строке подключения.
3. Сгенерируйте Argon2id-хеш пароля администратора командой `docker compose run --rm -e ADMIN_PASSWORD='your-long-password' app hash-admin-password` и запишите результат в `ADMIN_PASSWORD_HASH`.
4. Запустите стек:

   ```bash
   docker compose up -d --build --wait
   docker compose ps
   ```

   Compose поднимает PostgreSQL, применяет миграции одноразовым сервисом `migrate`, затем запускает приложение и Nginx.
5. Откройте `http://localhost` и войдите как администратор.

Для локального PostgreSQL без всего приложения см. [PostgreSQL development guide](docs/POSTGRES_LOCAL.md). Production deployment описан в [docs/DEPLOYMENT.md](docs/DEPLOYMENT.md), но запуск deployment script требует отдельного разрешения.

## Важные правила

- PostgreSQL — единственный storage backend приложения. RethinkDB не используется; исторические ADR оставлены только для контекста.
- `generate-tokens N` — вспомогательная CLI-команда для приглашений legacy-default кампании. Для новых кампаний используйте админ-панель.
- Не публикуйте PostgreSQL и порт приложения в интернет. Публичные порты — только 80/443 на Nginx.
- Не коммитьте `.env`, открытые пароли или файлы с одноразовыми токенами.

## Архитектурные решения

- [ADR 0001 — Campaign phases](docs/adr/0001-campaign-phases.md)
- [ADR 0004 — PostgreSQL storage and transactional outbox](docs/adr/0004-postgresql-storage.md)
- [Historical RethinkDB architecture decision](docs/ADR-RETHINKDB-REALTIME.md)
