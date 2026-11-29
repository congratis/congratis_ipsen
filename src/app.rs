use super::*;
use axum::{
    extract::DefaultBodyLimit,
    routing::{delete, get, post},
    Router,
};
use tower_http::{services::ServeDir, trace::TraceLayer};

pub(crate) async fn build_router(store: Store, config: &Config) -> anyhow::Result<Router> {
    let cleanup_store = store.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(60 * 60));
        loop {
            interval.tick().await;
            let now = chrono::Utc::now().timestamp();
            match cleanup_store.prune_auth_sessions(now).await {
                Ok(deleted) if deleted > 0 => {
                    tracing::info!(deleted, "removed expired or revoked auth sessions");
                }
                Ok(_) => {}
                Err(error) => {
                    tracing::warn!(?error, "auth session cleanup failed");
                }
            }
        }
    });

    let events = shared::realtime::greeting_events();
    let feed_store = store.clone();
    let feed_events = events.clone();
    tokio::spawn(async move {
        feed_store.supervise_changefeed(feed_events).await;
    });
    let presence_events = shared::realtime::presence_events();
    let state = AppState {
        store,
        events,
        presence_events,
        presence: Arc::new(Mutex::new(HashMap::new())),
        cookie_secure: config.cookie_secure,
    };

    let avatar_dir = config.avatar_dir.clone();
    if let Err(error) =
        remove_campaign_avatar_files(std::path::Path::new(&avatar_dir), &avatar_filenames).await
    {
        // Keep the campaign in "deleting" state with its persisted filename
        // snapshot. A subsequent request can retry filesystem cleanup safely.
        tracing::error!(
            ?error,
            campaign_id = %campaign_id,
            "campaign avatar cleanup failed; deletion remains retryable"
        );
        return Err(ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Не удалось удалить фотографии кампании; повторите попытку",
        ));
    }

    let finalized = state
        .store
        .finalize_campaign_deletion(&campaign_id)
        .await
        .map_err(|error| {
            tracing::error!(?error, campaign_id = %campaign_id, "campaign finalization failed");
            ApiError::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "Не удалось завершить удаление кампании",
            )
        })?;
    if !finalized {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "Кампания не найдена"));
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn admin_campaign_participants(
    State(state): State<AppState>,
    Extension(session): Extension<AuthSession>,
    axum::extract::Path(campaign_id): axum::extract::Path<String>,
) -> Result<Json<Vec<christmas_greetings::store::ParticipantSummary>>, ApiError> {
    if session.role != "admin" {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "Недостаточно прав"));
    }
    let participants = state.store.list_campaign_participants(&campaign_id).await.map_err(|error| {
        tracing::error!(?error, campaign_id = %campaign_id, "campaign participants lookup failed");
        ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "Не удалось загрузить участников кампании")
    })?;
    Ok(Json(participants))
}

async fn admin_add_campaign_invitations(
    State(state): State<AppState>,
    headers: HeaderMap,
    Extension(session): Extension<AuthSession>,
    axum::extract::Path(campaign_id): axum::extract::Path<String>,
    Json(payload): Json<AddCampaignInvitations>,
) -> Result<(StatusCode, Json<Vec<CreatedInvitation>>), ApiError> {
    if session.role != "admin" {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "Недостаточно прав"));
    }
    verify_csrf(&headers, &session)?;
    let count = payload.count;
    if !(1..=35).contains(&count) {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Количество приглашений должно быть от 1 до 35",
        ));
    }
    let existing = state.store.list_campaign_ornaments(&campaign_id).await.map_err(|error| {
        tracing::error!(?error, campaign_id = %campaign_id, "campaign invitation lookup failed");
        ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "Не удалось загрузить приглашения кампании")
    })?;
    let occupied: std::collections::HashSet<i16> =
        existing.iter().map(|item| item.ornament_number).collect();
    let available: Vec<i16> = (1..=35)
        .filter(|number| !occupied.contains(number))
        .take(count as usize)
        .collect();
    if available.len() != count as usize {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "В кампании недостаточно свободных номеров шаров",
        ));
    }
    let mut hashes = Vec::with_capacity(available.len());
    let mut invitations = Vec::with_capacity(available.len());
    for number in available {
        let token = random_secret();
        hashes.push((number, digest(&token)));
        invitations.push(CreatedInvitation {
            ornament_number: number,
            token,
        });
    }
    state.store.insert_campaign_invitations(&campaign_id, &hashes).await.map_err(|error| {
        tracing::error!(?error, campaign_id = %campaign_id, "adding campaign invitations failed");
        ApiError::new(StatusCode::CONFLICT, "Не удалось добавить приглашения; проверьте занятые номера и повторите попытку")
    })?;
    Ok((StatusCode::CREATED, Json(invitations)))
}

async fn admin_reissue_campaign_invitation(
    State(state): State<AppState>,
    headers: HeaderMap,
    Extension(session): Extension<AuthSession>,
    axum::extract::Path((campaign_id, number)): axum::extract::Path<(String, i16)>,
) -> Result<Json<serde_json::Value>, ApiError> {
    if session.role != "admin" {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "Недостаточно прав"));
    }
    verify_csrf(&headers, &session)?;
    if !(1..=35).contains(&number) {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Некорректный номер шара",
        ));
    }
    let token = random_secret();
    let changed = state.store.reissue_campaign_invitation(&campaign_id, number, &digest(&token)).await.map_err(|error| {
        tracing::error!(?error, campaign_id = %campaign_id, number, "campaign invitation reissue failed");
        ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "Не удалось перевыпустить приглашение")
    })?;
    if !changed {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "Приглашение уже активировано, использовано или не существует",
        ));
    }
    Ok(Json(
        serde_json::json!({"ornament_number":number,"token":token}),
    ))
}

async fn admin_revoke_campaign_invitation(
    State(state): State<AppState>,
    headers: HeaderMap,
    Extension(session): Extension<AuthSession>,
    axum::extract::Path((campaign_id, number)): axum::extract::Path<(String, i16)>,
) -> Result<StatusCode, ApiError> {
    if session.role != "admin" {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "Недостаточно прав"));
    }
    verify_csrf(&headers, &session)?;
    if !(1..=35).contains(&number) {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "Некорректный номер шара",
        ));
    }
    let changed = state.store.revoke_campaign_invitation(&campaign_id, number).await.map_err(|error| {
        tracing::error!(?error, campaign_id = %campaign_id, number, "campaign invitation revoke failed");
        ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "Не удалось отозвать приглашение")
    })?;
    if !changed {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "Приглашение уже активировано, использовано или не существует",
        ));
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Clone)]
struct PresenceRecord {
    connections: usize,
    last_activity: i64,
    filling: bool,
}

#[derive(Debug, Clone, Serialize)]
struct PresenceUpdate {
    kind: String,
    campaign_id: String,
    ornament_number: i16,
    online: bool,
    filling: bool,
    online_count: usize,
}

fn presence_message(update: &PresenceUpdate) -> Result<Message, serde_json::Error> {
    Ok(Message::Text(serde_json::to_string(update)?.into()))
}

async fn publish_presence(state: &AppState, campaign_id: &str, ornament_number: i16) {
    let now = chrono::Utc::now().timestamp();
    let presence = state.presence.lock().await;
    let online_count = presence
        .iter()
        .filter(|((campaign, _), record)| campaign == campaign_id && record.connections > 0)
        .count();
    let record = presence.get(&(campaign_id.to_owned(), ornament_number));
    let online = record.is_some_and(|item| item.connections > 0);
    let filling =
        record.is_some_and(|item| online && item.filling && now - item.last_activity <= 30);
    drop(presence);
    let _ = state.presence_events.send(PresenceUpdate {
        kind: "presence".into(),
        campaign_id: campaign_id.to_owned(),
        ornament_number,
        online,
        filling,
        online_count,
    });
}

async fn presence_connection(mut socket: WebSocket, state: AppState, session: AuthSession) {
    let is_admin = session.role == "admin";
    let campaign_id = session
        .campaign_id
        .clone()
        .unwrap_or_else(|| christmas_greetings::store::LEGACY_CAMPAIGN_ID.to_owned());
    let ornament_number = if is_admin {
        None
    } else {
        session.subject_id.parse::<i16>().ok()
    };
    let mut receiver = state.presence_events.subscribe();

    if let Some(number) = ornament_number {
        {
            let mut presence = state.presence.lock().await;
            let record = presence
                .entry((campaign_id.clone(), number))
                .or_insert(PresenceRecord {
                    connections: 0,
                    last_activity: 0,
                    filling: false,
                });
            record.connections += 1;
        }
        publish_presence(&state, &campaign_id, number).await;
    } else if is_admin {
        let snapshot = state.presence.lock().await.clone();
        for ((campaign, number), record) in snapshot {
            let now = chrono::Utc::now().timestamp();
            let online_count = state
                .presence
                .lock()
                .await
                .iter()
                .filter(|((id, _), value)| id == &campaign && value.connections > 0)
                .count();
            let update = PresenceUpdate {
                kind: "presence".into(),
                campaign_id: campaign,
                ornament_number: number,
                online: record.connections > 0,
                filling: record.connections > 0
                    && record.filling
                    && now - record.last_activity <= 30,
                online_count,
            };
            if let Ok(message) = presence_message(&update) {
                if socket.send(message).await.is_err() {
                    return;
                }
            }
        }
    } else {
        let _ = socket.close().await;
        return;
    }

    let mut ping_interval = tokio::time::interval(Duration::from_secs(20));
    let mut last_pong = Instant::now();
    loop {
        tokio::select! {
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Text(text))) if !is_admin => {
                        if let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) {
                            if value.get("type").and_then(|v| v.as_str()) == Some("activity") {
                                if let Some(number) = ornament_number {
                                    if let Some(record) = state.presence.lock().await.get_mut(&(campaign_id.clone(), number)) {
                                        record.last_activity = chrono::Utc::now().timestamp();
                                        record.filling = true;
                                    }
                                    publish_presence(&state, &campaign_id, number).await;
                                }
                            }
                        }
                    }
                    Some(Ok(Message::Pong(_))) => last_pong = Instant::now(),
                    Some(Ok(Message::Ping(payload))) => {
                        if socket.send(Message::Pong(payload)).await.is_err() { break; }
                    }
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                    _ => {}
                }
            }
            event = receiver.recv() => {
                if let Ok(update) = event {
                    if is_admin || update.campaign_id == campaign_id {
                        let outgoing = if is_admin {
                            presence_message(&update)
                        } else {
                            Ok(Message::Text(serde_json::json!({
                                "kind": "count",
                                "online_count": update.online_count
                            }).to_string().into()))
                        };
                        if let Ok(message) = outgoing {
                            if socket.send(message).await.is_err() { break; }
                        }
                    }
                }
            }
            _ = ping_interval.tick() => {
                if last_pong.elapsed() > Duration::from_secs(45) { break; }
                if socket.send(Message::Ping(Vec::new().into())).await.is_err() { break; }
                if let Some(number) = ornament_number {
                    let now = chrono::Utc::now().timestamp();
                    let expired = {
                        let mut presence = state.presence.lock().await;
                        if let Some(record) = presence.get_mut(&(campaign_id.clone(), number)) {
                            if record.filling && now - record.last_activity > 30 {
                                record.filling = false;
                                true
                            } else { false }
                        } else { false }
                    };
                    if expired { publish_presence(&state, &campaign_id, number).await; }
                }
            }
        }
    }

    if let Some(number) = ornament_number {
        let mut presence = state.presence.lock().await;
        let key = (campaign_id.clone(), number);
        if let Some(record) = presence.get_mut(&key) {
            record.connections = record.connections.saturating_sub(1);
            if record.connections == 0 {
                presence.remove(&key);
            }
        }
        drop(presence);
        publish_presence(&state, &campaign_id, number).await;
    }
}

async fn presence_ws(
    State(state): State<AppState>,
    Extension(session): Extension<AuthSession>,
    ws: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    if session.role != "admin" && session.role != "participant" {
        return Err(ApiError::new(StatusCode::FORBIDDEN, "Недостаточно прав"));
    }
    Ok(ws
        .on_upgrade(move |socket| presence_connection(socket, state, session))
        .into_response())
}

async fn sse_events(
    State(state): State<AppState>,
    Extension(session): Extension<AuthSession>,
) -> Result<Sse<impl futures::Stream<Item = Result<Event, Infallible>>>, ApiError> {
    let is_admin = session.role == "admin";
    let campaign_id = session
        .campaign_id
        .unwrap_or_else(|| christmas_greetings::store::LEGACY_CAMPAIGN_ID.to_owned());
    let receiver = state.events.subscribe();
    let stream = stream::unfold(
        (receiver, campaign_id, is_admin),
        |(mut receiver, campaign_id, is_admin)| async move {
            loop {
                let event = match receiver.recv().await {
                    Ok(greeting) if is_admin || greeting.campaign_id == campaign_id => {
                        Event::default()
                            .event("greeting")
                            .json_data(greeting)
                            .unwrap_or_else(|_| Event::default().event("resync").data("snapshot"))
                    }
                    Ok(_) => continue,
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        Event::default().event("resync").data("snapshot")
                    }
                    Err(broadcast::error::RecvError::Closed) => return None,
                };
                return Some((
                    Ok::<Event, Infallible>(event),
                    (receiver, campaign_id, is_admin),
                ));
            }
        },
    );
    Ok(Sse::new(stream).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("keep-alive"),
    ))
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();
    let store = Store::connect().await?;
    let cleanup_store = store.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(60 * 60));
        loop {
            interval.tick().await;
            let now = chrono::Utc::now().timestamp();
            match cleanup_store.prune_auth_sessions(now).await {
                Ok(deleted) if deleted > 0 => {
                    tracing::info!(deleted, "removed expired or revoked auth sessions");
                }
                Ok(_) => {}
                Err(error) => {
                    tracing::warn!(?error, "auth session cleanup failed");
                }
            }
        }
    });
    let (events, _) = broadcast::channel(256);
    let feed_store = store.clone();
    let feed_events = events.clone();
    tokio::spawn(async move {
        feed_store.supervise_changefeed(feed_events).await;
    });
    let (presence_events, _) = broadcast::channel(512);
    let state = AppState {
        store,
        events,
        presence_events,
        presence: Arc::new(Mutex::new(HashMap::new())),
        cookie_secure: config.cookie_secure,
    };
    let avatar_dir = env::var("AVATAR_DIR").unwrap_or_else(|_| "/data/avatars".to_owned());
    tokio::fs::create_dir_all(&avatar_dir).await?;
    let protected_routes = Router::new()
        .route("/api/auth/logout", post(logout))
        .route("/api/me", get(me))
        .route("/api/events", get(sse_events))
        .route("/api/presence", get(presence_ws))
        .route("/api/greetings", get(list_greetings).post(submit))
        .route("/api/greetings/{number}/like", post(toggle_greeting_like))
        .route("/api/leaderboard", get(leaderboard))
        .route("/api/campaign", get(campaign_summary))
        .route("/api/admin/campaign", post(admin_create_campaign))
        .route(
            "/api/admin/campaigns",
            get(admin_list_campaigns).post(admin_create_named_campaign),
        )
        .route(
            "/api/admin/campaigns/{campaign_id}",
            delete(admin_delete_campaign),
        )
        .route(
            "/api/admin/campaigns/{campaign_id}/participants",
            get(admin_campaign_participants),
        )
        .route(
            "/api/admin/campaigns/{campaign_id}/invitations",
            post(admin_add_campaign_invitations),
        )
        .route(
            "/api/admin/campaigns/{campaign_id}/invitations/{number}/reissue",
            post(admin_reissue_campaign_invitation),
        )
        .route(
            "/api/admin/campaigns/{campaign_id}/invitations/{number}/revoke",
            post(admin_revoke_campaign_invitation),
        )
        .route("/api/admin/participants", get(admin_participants))
        .route(
            "/api/admin/invitations/{number}/reissue",
            post(admin_reissue_invitation),
        )
        .route(
            "/api/admin/invitations/{number}/revoke",
            post(admin_revoke_invitation),
        )
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            require_session,
        ));

    let app = Router::new()
        .route("/api/health", get(health))
        .route("/api/auth/participant/exchange", post(participant_exchange))
        .route("/api/auth/admin/login", post(admin_login))
        .merge(protected_routes)
        .nest_service("/avatars", ServeDir::new(&avatar_dir))
        .fallback_service(ServeDir::new("frontend").append_index_html_on_directories(true))
        .with_state(state)
        .layer(DefaultBodyLimit::max(7 * 1024 * 1024))
        .layer(TraceLayer::new_for_http());

    Ok(app)
}
