# API contracts

Документ фиксирует внешние HTTP и realtime контракты. Это описание совместимости, а не предложение менять API. Точные DTO и маршруты в случае расхождения определяются реализацией backend и проверками API smoke/E2E.

## Общие правила

- JSON request/response там, где endpoint принимает или возвращает JSON.
- Ошибка имеет JSON-форму `{"message":"..."}`; HTTP status остаётся значимым.
- Не менять имена полей, типы, nullability, status codes, cookie attributes и поведение CSRF без отдельного решения.
- Participant endpoints ограничены campaign scope из активной сессии; admin endpoints требуют admin role.
- Не возвращать raw invitation/session secret после первоначального выпуска.

## Authentication

| Операция | Назначение | Важные гарантии |
|---|---|---|
| `POST /api/participant/exchange` | обмен одноразового invitation token на participant session | token валидируется, активируется атомарно/однократно; session привязана к campaign |
| `POST /api/admin/login` | admin login | Argon2 password verification; выдача admin session |
| `GET /api/me` | текущий субъект | возвращает subject, role и CSRF token |
| `POST /api/logout` | завершение сессии | revoke server-side session и очистка cookies |

Cookies: `congratis_session` (HttpOnly) и `congratis_csrf`; оба SameSite=Strict, Path=/, Max-Age соответствует TTL; Secure включается production-конфигурацией. Секрет сессии — 64 hex chars; в БД хранится digest, не raw secret. Для защищённых изменяющих запросов CSRF cookie сравнивается с `x-csrf-token` и проверяется digest относительно session.

## Campaigns and administration

Campaign endpoints создают/перечисляют кампании, возвращают summary, позволяют добавить приглашения и удалить кампанию. Ограничение размера кампании — 1–35 участников. Удаление требует точного совпадения confirm name; `legacy-default` удалить нельзя. Campaign IDs не должны позволять читать/изменять данные другой кампании.

## Invitations and participants

- Приглашение содержит одноразовый token; в хранилище должен находиться только его hash.
- Активация приглашения создаёт participant session и связывает participant с campaign.
- Reissue/revoke разрешены только для подходящих неиспользованных приглашений согласно текущей логике.
- Participant listing — административная проекция; поля online/filling могут обновляться realtime и не являются постоянным состоянием поздравления.

## Greetings and likes

- Участник может отправить не более одного поздравления.
- Greeting относится к конкретной кампании и ornament/participant.
- Like toggle и подсчёт лайков не должны смешивать кампании.
- Avatar upload/data URL проходит существующие ограничения размера/типа и управляемое хранение файлов.
- Leaderboard — производная проекция поздравлений/лайков; не отдельный источник истины.

## Realtime

- SSE доставляет изменения поздравлений/дерева подписанным клиентам.
- WebSocket используется для presence (online/filling/activity), не заменяется polling/heartbeat.
- При disconnect ресурсы подписки/соединения освобождаются; потеря realtime соединения не должна приводить к потере уже сохранённых данных.
- События должны быть scoped по campaign и не раскрывать данные другой кампании.

## Compatibility checklist для изменения API

- [ ] request JSON: поля, типы, optional/default значения;
- [ ] response JSON: поля, типы, nullability;
- [ ] HTTP status codes и error body;
- [ ] auth role и campaign scope;
- [ ] cookies, CSRF и session lifecycle;
- [ ] SSE event names/payload и WebSocket messages;
- [ ] frontend API client и E2E expectations;
- [ ] production API smoke.
