# congratis-web: структура модулей

```
src/
├── lib.rs                  точка входа (#[wasm_bindgen(start)] main) + объявление модулей
├── prelude.rs              внешние зависимости (dominator, web_sys, serde…) одним местом
├── route.rs                Route + разбор hash-URL
├── models.rs               DTO ответов API (serde)
├── state.rs                AppState, типы SSE/WebSocket-соединений
├── util.rs                 trace, set_note
├── api.rs                  HTTP-клиент: api_request, get/post/delete_json, fetch_me
├── session.rs              restore_session, reset_session_state, load_session_data, begin_invitation
├── data.rs                 загрузчики данных (greetings, participants, campaigns) + лайки
├── avatars.rs              предзагрузка аватарок
├── draft.rs                черновики в localStorage
├── dialog.rs               фокус-ловушка, возврат фокуса, клавиатура в <dialog>
├── presentation.rs         режим презентации: слайды, таймеры, аудио
├── realtime/
│   ├── sse.rs              Server-Sent Events
│   └── presence.rs         WebSocket-присутствие (online_count)
├── views/
│   ├── components.rs       field, ipsen_brand, avatar_dom
│   ├── ornaments.rs        раскладка игрушек на ёлке
│   ├── participant.rs      экран участника
│   ├── submission_form.rs  форма отправки поздравления
│   ├── landing.rs          лендинг + loading
│   └── admin/{screen,login,campaigns,participants}.rs
└── app.rs                  render / render_route / watch_routes
```

Зависимости направлены вниз: `views → realtime/presentation/dialog → data/session/api → state/models/route`.
`views` не импортируются из слоёв ниже. Видимость: `pub(crate)` только у того, что реально используется в других модулях.
Дальнейший шаг (вне этого патча): разбить `views/participant.rs::participant_tree` (~450 строк) на подкомпоненты.
