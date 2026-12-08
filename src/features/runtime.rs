use crate::{ApiError, AppState};
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Extension, State,
    },
    http::StatusCode,
    response::{
        sse::{Event, KeepAlive, Sse},
        IntoResponse, Response,
    },
    Json,
};
use christmas_greetings::postgres::store::AuthSession;
use congratis_api_types::presence::PresenceMsg;
use futures::{stream, SinkExt};
use std::{
    collections::HashMap,
    convert::Infallible,
    time::{Duration, Instant},
};
use tokio::sync::broadcast;

pub(crate) async fn health(State(state): State<AppState>) -> Result<impl IntoResponse, ApiError> {
    state.store.ping().await.map_err(|e| {
        tracing::error!(?e, "database health check failed");
        ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
    })?;
    Ok((StatusCode::OK, Json(serde_json::json!({"status":"ok"}))))
}

#[derive(Clone)]
pub(crate) struct PresenceRecord {
    connections: usize,
    last_activity: i64,
    filling: bool,
}

impl PresenceRecord {
    fn is_filling(&self, now: i64) -> bool {
        self.connections > 0 && self.filling && now.saturating_sub(self.last_activity) <= 30
    }

    fn expire_filling(&mut self, now: i64) -> bool {
        if self.filling && now.saturating_sub(self.last_activity) > 30 {
            self.filling = false;
            true
        } else {
            false
        }
    }
}

fn presence_message(update: &PresenceMsg) -> Result<Message, serde_json::Error> {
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
    let filling = record.is_some_and(|item| online && item.is_filling(now));
    drop(presence);
    let _ = state.presence_events.send(PresenceMsg::Presence {
        campaign_id: campaign_id.to_owned(),
        ornament_number,
        online,
        filling,
        online_count,
    });
}

async fn presence_connection(mut socket: WebSocket, state: AppState, session: AuthSession) {
    let is_admin = session.principal.is_admin();
    let campaign_id = session.principal.campaign_scope().to_owned();
    let ornament_number = session.principal.participant_slot();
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
        let online_counts = snapshot.iter().fold(
            HashMap::<String, usize>::new(),
            |mut counts, ((campaign, _), record)| {
                if record.connections > 0 {
                    *counts.entry(campaign.clone()).or_default() += 1;
                }
                counts
            },
        );
        let now = chrono::Utc::now().timestamp();
        for ((campaign, number), record) in snapshot {
            let online_count = online_counts.get(&campaign).copied().unwrap_or_default();
            let update = PresenceMsg::Presence {
                campaign_id: campaign,
                ornament_number: number,
                online: record.connections > 0,
                filling: record.is_filling(now),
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
                    let belongs_to_campaign = match &update {
                        PresenceMsg::Presence {
                            campaign_id: update_campaign_id,
                            ..
                        } => update_campaign_id == &campaign_id,
                        PresenceMsg::Count { .. } => false,
                    };
                    if is_admin || belongs_to_campaign {
                        let outgoing = if is_admin {
                            presence_message(&update)
                        } else {
                            presence_message(&PresenceMsg::Count {
                                online_count: match &update {
                                    PresenceMsg::Presence { online_count, .. } => *online_count,
                                    PresenceMsg::Count { online_count } => *online_count,
                                },
                            })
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
                            record.expire_filling(now)
                        } else {
                            false
                        }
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

pub(crate) async fn presence_ws(
    State(state): State<AppState>,
    Extension(session): Extension<AuthSession>,
    ws: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    Ok(ws
        .on_upgrade(move |socket| presence_connection(socket, state, session))
        .into_response())
}

pub(crate) async fn sse_events(
    State(state): State<AppState>,
    Extension(session): Extension<AuthSession>,
) -> Result<Sse<impl futures::Stream<Item = Result<Event, Infallible>>>, ApiError> {
    let is_admin = session.principal.is_admin();
    let campaign_id = session.principal.campaign_scope().to_owned();
    let session_id = session.id.clone();

    // Subscribe first, then verify the database state. A revocation racing with
    // this check is either observed by the query or already queued in this receiver.
    let receiver = state.events.subscribe();
    let active = state
        .store
        .is_auth_session_active(&session_id)
        .await
        .map_err(|error| {
            tracing::error!(?error, "SSE session revalidation failed");
            ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, "Ошибка проверки сессии")
        })?;
    if !active {
        return Err(ApiError::new(
            StatusCode::UNAUTHORIZED,
            "Сессия отозвана или истекла",
        ));
    }

    let store = state.store.clone();
    let stream = stream::unfold(
        (receiver, campaign_id, is_admin, session_id, store, false),
        |(mut receiver, campaign_id, is_admin, session_id, store, closed)| async move {
            if closed {
                return None;
            }
            loop {
                let event = match receiver.recv().await {
                    Ok(outbox_event) if outbox_event.event_type == "session_revoked" => {
                        if outbox_event.targets_session(&session_id) {
                            let event = outbox_event.to_sse_event().unwrap_or_else(|_| {
                                Event::default().event("resync").data("snapshot")
                            });
                            return Some((
                                Ok::<Event, Infallible>(event),
                                (receiver, campaign_id, is_admin, session_id, store, true),
                            ));
                        }
                        continue;
                    }
                    Ok(outbox_event)
                        if is_admin || outbox_event.belongs_to_campaign(&campaign_id) =>
                    {
                        outbox_event
                            .to_sse_event()
                            .unwrap_or_else(|_| Event::default().event("resync").data("snapshot"))
                    }
                    Ok(_) => continue,
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        match store.is_auth_session_active(&session_id).await {
                            Ok(true) => Event::default().event("resync").data("snapshot"),
                            Ok(false) => return None,
                            Err(error) => {
                                tracing::error!(?error, "SSE session check after lag failed");
                                return None;
                            }
                        }
                    }
                    Err(broadcast::error::RecvError::Closed) => return None,
                };
                return Some((
                    Ok::<Event, Infallible>(event),
                    (receiver, campaign_id, is_admin, session_id, store, false),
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

#[cfg(test)]
mod tests {
    use super::PresenceRecord;

    fn active_record(last_activity: i64) -> PresenceRecord {
        PresenceRecord {
            connections: 1,
            last_activity,
            filling: true,
        }
    }

    #[test]
    fn filling_presence_remains_active_for_thirty_seconds() {
        let record = active_record(100);
        assert!(record.is_filling(100));
        assert!(record.is_filling(130));
        assert!(!record.is_filling(131));
    }

    #[test]
    fn filling_presence_expires_only_after_thirty_seconds() {
        let mut record = active_record(100);
        assert!(!record.expire_filling(130));
        assert!(record.filling);
        assert!(record.expire_filling(131));
        assert!(!record.filling);
        assert!(!record.expire_filling(132));
    }

    #[test]
    fn disconnected_participant_is_never_reported_as_filling() {
        let mut record = active_record(100);
        record.connections = 0;
        assert!(!record.is_filling(100));
    }
}
