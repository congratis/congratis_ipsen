# API contracts

Документ описывает целевой внешний HTTP и realtime контракт Congratis. Для кампаний с фазами этот документ является нормативным контрактом: DTO и правила доступа определяются фазой, а не удобством текущей реализации. Изменения вводятся поэтапно отдельными PR; до реализации соответствующий endpoint может отсутствовать.

## Общие правила

- JSON request/response там, где endpoint принимает или возвращает JSON.
- Ошибки фазовых операций имеют стабильную форму:
  ```json
  {
    "code": "PHASE_FORBIDDEN",
    "message": "Operation is not allowed in the current campaign phase",
    "current_phase": "voting",
    "allowed_phases": ["writing"]
  }
  ```
  `current_phase` может быть `null`, если кампания/фаза не определена; `allowed_phases` — массив допустимых фаз (пустой, если операция не допускается ни в одной фазе). Для ошибок, не относящихся к фазам, сохраняется совместимость существующего error mapping, пока отдельный контракт не определит иное.
- Фазы кампании: `writing`, `voting`, `presentation`. Переходы только вперёд: writing → voting → presentation. Обратные переходы и пропуск фазы запрещены.
- Жизненный цикл кампании (`status`, например `active/deleting`) независим от пользовательской фазы (`phase`). Удаление кампании не является фазой.
- Participant endpoints ограничены campaign scope из активной сессии; admin endpoints требуют admin role и CSRF для изменяющих запросов.
- Не возвращать raw invitation/session secret после первоначального выпуска.

## Authentication

| Операция | Назначение | Важные гарантии |
|---|---|---|
| `POST /api/participant/exchange` | обмен одноразового invitation token на participant session | token валидируется, активируется однократно; session привязана к campaign |
| `POST /api/admin/login` | admin login | Argon2 password verification; выдача admin session |
| `GET /api/me` | текущий субъект | возвращает subject, role и CSRF token |
| `POST /api/logout` | завершение сессии | revoke server-side session и очистка cookies |

Cookies: `congratis_session` (HttpOnly) и `congratis_csrf`; оба SameSite=Strict, Path=/, Max-Age соответствует TTL; Secure включается production-конфигурацией. Секрет сессии — 64 hex chars; в БД хранится digest, не raw secret. Для защищённых изменяющих запросов CSRF cookie сравнивается с `x-csrf-token` и проверяется digest относительно session.

## Campaigns and phases

### Campaign summary

`GET /api/campaign/summary` доступен во всех фазах. Пример общей части ответа:

```json
{
  "campaign_id": "campaign-id",
  "status": "active",
  "phase": "writing",
  "participants_count": 20,
  "submitted_count": 7,
  "online_count": 4,
  "filled_balls": [1, 2, 4, 5, 8, 9, 10]
}
```

В `voting` summary дополнительно содержит бюджет лайков текущего участника:

```json
{ "phase": "voting", "like_budget": { "limit": 5, "used": 2, "remaining": 3 } }
```

Лимит вычисляется как `min(5, submitted_authors - 1)`; бюджет относится к текущему голосующему. Не включать сведения о том, какие именно поздравления он лайкнул.

### Advance phase (admin)

`POST /api/admin/campaigns/{id}/phase/advance`

Требует admin role и CSRF. Body:

```json
{ "expected_phase": "writing" }
```

Успешный ответ содержит новую фазу:

```json
{ "campaign_id": "campaign-id", "previous_phase": "writing", "phase": "voting" }
```

Сервер выполняет conditional atomic update кампании: переход разрешён, только если сохранённая фаза равна `expected_phase` и следующая фаза существует. Конкурирующие запросы не могут выполнить один переход дважды: один запрос выигрывает compare-and-set, остальные получают `409 PHASE_MISMATCH`. Переход назад запрещён. Для попытки перейти из финальной фазы возвращается `409 ALREADY_FINAL`.

Переход writing → voting требует не менее трёх отправленных поздравлений. Иначе `409 NOT_ENOUGH_GREETINGS` с `required: 3` и фактическим количеством в дополнительном поле `details`. Размер кампании при создании остаётся 1–35; минимальный размер кампании не меняется. Кампании с 1–2 участниками остаются допустимыми, но не могут перейти в voting, пока условие не выполнено.

При переходе writing → voting сервер в одной PostgreSQL-транзакции деактивирует неиспользованные приглашения участников без поздравления и отзывает все их активные participant sessions. В той же транзакции обновляется `campaigns.phase` и создаётся запись `phase_changed` в `event_outbox`. Dispatcher публикует событие только после commit; при сбое после commit запись остаётся в outbox для повторной доставки. Отдельный transition marker, compensating cleanup и reconciler для перехода фаз не нужны. Файлы аватаров не изменяются. См. ADR 0001.

Коды ошибок фазовых операций:
- `PHASE_FORBIDDEN` — операция запрещена в текущей фазе;
- `PHASE_MISMATCH` — `expected_phase` не совпал с текущей фазой (включая проигравший конкурентный advance);
- `ALREADY_FINAL` — текущая фаза финальная;
- `NOT_ENOUGH_GREETINGS` — для voting отправлено менее трёх поздравлений; `details` содержит `required` и `actual`;
- `LIKE_LIMIT_REACHED` — исчерпан бюджет лайков;
- `CANNOT_LIKE_OWN` — попытка лайкнуть своё поздравление;
- `INVITATION_DEACTIVATED` — приглашение деактивировано при переходе в voting.

Для `PHASE_MISMATCH`, `ALREADY_FINAL` и `NOT_ENOUGH_GREETINGS` используется HTTP 409. `NOT_ENOUGH_GREETINGS` имеет форму `{"code":"NOT_ENOUGH_GREETINGS","message":"...","details":{"required":3,"actual":2}}`. `PHASE_MISMATCH` не изменяет данные и не создаёт outbox event. Успешный `phase_changed` имеет campaign scope и payload `{"campaign_id":"<campaign-id>","phase":"voting"}` либо `{"campaign_id":"<campaign-id>","phase":"presentation"}`; событие доступно клиентам только после commit.

## Invitations and participants

- Приглашение содержит одноразовый token; в хранилище должен находиться только его hash.
- Активация приглашения создаёт participant session и связывает participant с campaign.
- Первичная активация invitation token разрешена только в `writing`. После активации персональная ссылка остаётся многоразовой: участник может повторно обменять её на новую сессию в любой фазе активной кампании; при обмене предыдущая participant session этого слота отзывается.
- Добавление новых приглашений и обычный revoke неактивированного приглашения разрешены только в `writing`. Revoke не отзывает уже активированное приглашение.
- Emergency reissue разрешён администратору в любой фазе активной кампании, в том числе для уже активированного участника. Он заменяет token hash и отзывает существующие participant sessions этого слота; timestamp первой активации сохраняется.
- При переходе в `voting` неиспользованные приглашения участников без поздравления получают состояние `deactivated`; такие ссылки нельзя обменять или перевыпустить. Деактивация и отзыв сессий происходят атомарно с переходом фазы.
- Participant listing — административная проекция; online/filling обновляются realtime и не являются постоянным состоянием поздравления.
- `display_name` — одно поле с отображением «Фамилия Имя».

## Greetings and likes

### Activity metadata and voting anonymity

`GET /api/activity` is available in all campaign phases and intentionally exposes
who submitted a greeting, the original `participant_number`, avatar metadata,
and `submitted_at` for the live activity feed. This is a deliberate product
compromise: during voting, participants may see who has submitted, but must not
be able to associate an author with a voting card.

The activity DTO does not contain a greeting ID or greeting text. Its
`participant_number` is the original roster slot. By contrast,
`VotingGreeting::ornament_number` is a synthetic, per-session card position.
The voting DTO contains neither `participant_number`, author metadata, nor
`submitted_at`. These projections have no common serialized field and no
join key; do not add one in future changes. A serialization test enforces this
field separation.

### Phase-specific greeting projections

`GET /api/greetings` возвращает discriminated union с явным `phase`. Сервер использует отдельный DTO для каждой фазы; запрещено сериализовать общий DTO и надеяться, что клиент скроет поля.

Каждое поздравление имеет стабильный публичный UUID `id`; операции лайка адресуют его, а не номер слота участника. В `voting` поле `ornament_number` (если нужно клиенту для локальной навигации) является синтетическим порядковым номером персональной выдачи и не совпадает с исходным номером слота. Порядок детерминирован в рамках participant session, но индивидуален для каждой сессии.

**writing** — участник видит собственное поздравление, если оно отправлено. Чужой текст не возвращается ни одному участнику. Административные права не являются исключением из приватности текстов на этом endpoint. Пример:

```json
{
  "phase": "writing",
  "items": [
    { "id": "greeting-1", "number": 1, "is_mine": true, "message": "Моё поздравление" }
  ]
}
```

**voting** — все отправленные поздравления доступны анонимно. В ответе не должно быть полей `author`, `avatar_url`, `participant_id`, `likes_count`, `submitted_at` или других данных, позволяющих восстановить автора/время. Пример:

```json
{
  "phase": "voting",
  "items": [
    { "id": "greeting-1", "number": 1, "message": "Текст поздравления", "is_mine": false, "liked_by_me": true }
  ]
}
```

Сервер не включает автора и лайк-счётчик даже для администратора. Порядок карточек стабилен в пределах одной выдачи, но индивидуален для каждого голосующего; он не должен раскрывать исходный номер/порядок участника.

**presentation** — поздравления показываются с автором и аватаром:

```json
{
  "phase": "presentation",
  "items": [
    {
      "id": "greeting-1",
      "message": "Текст поздравления",
      "author": { "display_name": "Иванов Иван", "avatar_url": null }
    }
  ]
}
```

### Likes

`PUT /api/greetings/{id}/like` создаёт лайк; `DELETE /api/greetings/{id}/like` снимает лайк. Оба endpoint доступны только в `voting`, идемпотентны и требуют активную participant session и CSRF.

- Лимит на голосующего: `min(5, submitted_authors - 1)`.
- Нельзя лайкнуть своё поздравление. На своей карточке heart control отсутствует; прямой запрос получает `403 CANNOT_LIKE_OWN`.
- При исчерпании лимита новый лайк получает `409 LIKE_LIMIT_REACHED`; снятие лайка разрешено.
- Повторный PUT не увеличивает счётчик; повторный DELETE остаётся успешным no-op.
- Параллельные PUT не могут превысить лимит. Проверка и резервирование бюджета должны быть атомарны относительно одного голосующего.
- Счётчики лайков не показываются ни в UI, ни в API до presentation; идентичность голосовавших и соответствие «голосующий → поздравление» не доступны никому, включая администратора.
- Like events не рассылаются через SSE/WebSocket.

## Roster and results

### `GET /api/roster`

- В `writing` возвращает список тех, кто отправил поздравление (без текста).
- В `voting` возвращает `409 PHASE_FORBIDDEN`; roster не должен позволять связать анонимные карточки с участниками.
- В `presentation` возвращает текущий online roster с `display_name` и `avatar_url`.
- В presentation UI этот roster заменяет ленту «кто отправил».

### `GET /api/results`

Доступен только в `presentation`; в других фазах возвращает `409 PHASE_FORBIDDEN`. Результат — олимпийский рейтинг по числу лайков: одинаковое число лайков означает одинаковое место, следующее место пропускается (1, 1, 3). В подиум входят все участники с местом ≤ 3 и числом лайков > 0. Tie-break по имени, времени или ID запрещён. Если лайков нет, подиум пустой.

Пример ответа:

```json
{
  "phase": "presentation",
  "podium": [
    { "rank": 1, "greeting_id": "g1", "display_name": "Иванов Иван", "likes_count": 4 },
    { "rank": 1, "greeting_id": "g2", "display_name": "Петров Пётр", "likes_count": 4 },
    { "rank": 3, "greeting_id": "g3", "display_name": "Сидоров Сидор", "likes_count": 2 }
  ]
}
```

Если на первом месте ничья у четырёх участников, все четверо входят в podium, а места ниже не добавляются, поскольку их rank больше 3.

## Realtime

- SSE scoped по campaign; это уведомительный канал, не источник истины.
- Допустимые события фазовой модели:
  - `phase_changed` — после успешной финализации перехода, без секретов и приватных данных;
  - `greeting_submitted` — только в writing, без текста и содержимого поздравления;
  - `presence_changed` — изменение presence, без лайков.
- Не отправлять событие с полным greeting DTO. Like events не публиковать.
- WebSocket остаётся транспортом presence. В writing клиент может показывать online count; в presentation — roster с аватаром и display name. В voting roster не отдаётся.
- При disconnect ресурсы подписки/соединения освобождаются; потеря realtime соединения не должна приводить к потере сохранённых данных. После reconnect клиент сверяет состояние через summary/phase-appropriate endpoints.
- События scoped по campaign и не раскрывают данные другой кампании.

## Compatibility checklist для изменения API

- [ ] request JSON: поля, типы, optional/default значения;
- [ ] response JSON: поля, типы, nullability и phase-specific DTO;
- [ ] HTTP status codes и error body;
- [ ] auth role, campaign scope и CSRF;
- [ ] cookies и session lifecycle;
- [ ] invitation deactivation/revocation semantics;
- [ ] SSE event names/payload и WebSocket messages;
- [ ] frontend API client и E2E expectations;
- [ ] отсутствие запрещённых полей проверено тестами сериализации;
- [ ] parallel like/advance race tests;
- [ ] production API smoke (только в отдельно авторизованной операционной задаче).
