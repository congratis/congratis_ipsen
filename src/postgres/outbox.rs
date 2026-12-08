use std::time::Duration;

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{postgres::PgListener, PgPool, Postgres, Transaction};
use tokio::sync::broadcast;

pub const OUTBOX_CHANNEL: &str = "congratis_outbox";

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct PgOutboxEvent {
    pub id: i64,
    pub event_type: String,
    pub payload: Value,
    pub created_at: DateTime<Utc>,
}

impl PgOutboxEvent {
    /// Keeps participant SSE delivery scoped to the owning campaign.
    pub fn belongs_to_campaign(&self, campaign_id: &str) -> bool {
        self.payload.get("campaign_id").and_then(Value::as_str) == Some(campaign_id)
    }

    /// Addressed session events must never be treated as campaign-wide events.
    pub fn targets_session(&self, session_id: &str) -> bool {
        self.event_type == "session_revoked"
            && self
                .payload
                .get("target_session_id")
                .and_then(Value::as_str)
                == Some(session_id)
    }

    /// Converts a committed outbox record to the existing SSE event envelope.
    /// The stable outbox ID is exposed as the SSE event ID for deduplication.
    pub fn to_sse_event(&self) -> anyhow::Result<axum::response::sse::Event> {
        Ok(axum::response::sse::Event::default()
            .id(self.id.to_string())
            .event(self.event_type.clone())
            .json_data(&self.payload)?)
    }
}

/// Payload of the `phase_changed` event.
///
/// `campaign_id` is required: participant SSE delivery is scoped by
/// `PgOutboxEvent::belongs_to_campaign`, which reads `payload.campaign_id`.
/// Without it only administrators (who bypass the filter) receive the event.
pub(super) fn phase_changed_payload(campaign_id: &str, phase: &str) -> Value {
    serde_json::json!({ "campaign_id": campaign_id, "phase": phase })
}

/// Payload for an addressed participant-session revocation.
/// The identifier is a stored digest, never the raw cookie secret.
pub(super) fn session_revoked_payload(target_session_id: &str) -> Value {
    serde_json::json!({
        "target_session_id": target_session_id,
        "reason": "replaced"
    })
}

/// Adds a durable event and a transactional wake-up notification.
/// PostgreSQL delivers NOTIFY only after the surrounding transaction commits.
pub(super) async fn enqueue_outbox_event(
    tx: &mut Transaction<'_, Postgres>,
    campaign_id: &str,
    event_type: &str,
    payload: Value,
) -> Result<i64> {
    let event_id: i64 = sqlx::query_scalar(
        "INSERT INTO event_outbox (campaign_id, event_type, payload) \
         VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(campaign_id)
    .bind(event_type)
    .bind(payload)
    .fetch_one(&mut **tx)
    .await
    .context("persisting transactional outbox event")?;

    sqlx::query("SELECT pg_notify($1, $2)")
        .bind(OUTBOX_CHANNEL)
        .bind(event_id.to_string())
        .execute(&mut **tx)
        .await
        .context("scheduling transactional outbox notification")?;

    Ok(event_id)
}

/// Single-instance PostgreSQL outbox dispatcher.
///
/// It polls in ID order after every notification and periodically as a fallback.
/// It intentionally has no monotonic cursor: a lower ID can commit after a
/// higher ID when transactions allocate identity values concurrently.
#[derive(Clone)]
pub struct PgOutboxDispatcher {
    pool: PgPool,
    poll_interval: Duration,
}

impl PgOutboxDispatcher {
    pub fn new(pool: PgPool) -> Self {
        Self {
            pool,
            poll_interval: Duration::from_secs(1),
        }
    }

    pub fn with_poll_interval(mut self, interval: Duration) -> Self {
        self.poll_interval = interval.max(Duration::from_millis(10));
        self
    }

    /// Dispatches one oldest pending event. The caller must run only one
    /// dispatcher per database because delivery state is global to this app.
    /// A crash after broadcast but before marking can produce a duplicate;
    /// consumers use the stable outbox ID to deduplicate if needed.
    pub async fn dispatch_pending_once(
        &self,
        events: &broadcast::Sender<PgOutboxEvent>,
    ) -> Result<bool> {
        let event: Option<PgOutboxEvent> = sqlx::query_as(
            "SELECT id, event_type, payload, created_at \
             FROM event_outbox WHERE dispatched_at IS NULL ORDER BY id LIMIT 1",
        )
        .fetch_optional(&self.pool)
        .await
        .context("loading next pending outbox event")?;

        let Some(event) = event else {
            return Ok(false);
        };

        // A missing local subscriber is not a delivery failure: browser clients
        // reconcile from the authoritative API snapshot on connect/reconnect.
        let _ = events.send(event.clone());

        let updated = sqlx::query(
            "UPDATE event_outbox SET dispatched_at = now() \
             WHERE id = $1 AND dispatched_at IS NULL",
        )
        .bind(event.id)
        .execute(&self.pool)
        .await
        .context("marking outbox event dispatched")?;

        if updated.rows_affected() != 1 {
            anyhow::bail!("outbox event {} was concurrently dispatched", event.id);
        }

        Ok(true)
    }

    pub async fn run(self, events: broadcast::Sender<PgOutboxEvent>) -> Result<()> {
        // LISTEN/NOTIFY is an optimization, not a dependency. If it cannot be
        // established or later disconnects, ordered polling continues to drain
        // the durable outbox without dropping committed events.
        let mut listener = match PgListener::connect_with(&self.pool).await {
            Ok(mut listener) => match listener.listen(OUTBOX_CHANNEL).await {
                Ok(()) => Some(listener),
                Err(error) => {
                    tracing::warn!(
                        ?error,
                        "PostgreSQL outbox LISTEN failed; using polling fallback"
                    );
                    None
                }
            },
            Err(error) => {
                tracing::warn!(
                    ?error,
                    "PostgreSQL outbox listener unavailable; using polling fallback"
                );
                None
            }
        };

        let mut poll = tokio::time::interval(self.poll_interval);
        loop {
            if let Some(active_listener) = listener.as_mut() {
                let receive_error = tokio::select! {
                    _ = poll.tick() => None,
                    notification = active_listener.recv() => notification.err(),
                };
                if let Some(error) = receive_error {
                    tracing::warn!(
                        ?error,
                        "PostgreSQL outbox listener disconnected; switching to polling fallback"
                    );
                    listener = None;
                }
            } else {
                poll.tick().await;
            }

            loop {
                match self.dispatch_pending_once(&events).await {
                    Ok(true) => continue,
                    Ok(false) => break,
                    Err(error) => {
                        tracing::error!(?error, "PostgreSQL outbox dispatch failed; will retry");
                        break;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{enqueue_outbox_event, OUTBOX_CHANNEL};
    use crate::postgres::PgPoolConfig;
    use serde_json::json;
    use sqlx::{postgres::PgListener, PgPool};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    async fn test_pool() -> PgPool {
        PgPoolConfig::from_env()
            .expect("DATABASE_URL must be configured")
            .connect_and_verify()
            .await
            .expect("PostgreSQL 18 schema must be migrated")
    }

    #[tokio::test]
    #[ignore = "requires a migrated PostgreSQL 18 database (run in the postgres CI job)"]
    async fn outbox_notifications_are_transactional() {
        let pool = test_pool().await;
        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock")
            .as_nanos();
        let campaign_id = format!("pg4-outbox-{}-{suffix}", std::process::id());

        sqlx::query("INSERT INTO campaigns (id, name) VALUES ($1, $2)")
            .bind(&campaign_id)
            .bind("PG4 outbox transaction test")
            .execute(&pool)
            .await
            .expect("create outbox test campaign");

        let mut listener = PgListener::connect_with(&pool)
            .await
            .expect("connect PostgreSQL notification listener");
        listener
            .listen(OUTBOX_CHANNEL)
            .await
            .expect("listen for outbox notifications");

        let mut rolled_back = pool.begin().await.expect("begin rollback transaction");
        let rolled_back_id = enqueue_outbox_event(
            &mut rolled_back,
            &campaign_id,
            "test.rollback",
            json!({"campaign_id": campaign_id, "case": "rollback"}),
        )
        .await
        .expect("enqueue event in rollback transaction");
        rolled_back.rollback().await.expect("rollback outbox event");

        let rolled_back_count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM event_outbox WHERE id = $1")
                .bind(rolled_back_id)
                .fetch_one(&pool)
                .await
                .expect("check rolled back outbox row");
        assert_eq!(rolled_back_count, 0);
        let rollback_notification = tokio::time::timeout(Duration::from_millis(150), async {
            loop {
                let notification = listener
                    .recv()
                    .await
                    .expect("receive PostgreSQL notification");
                if notification.payload() == rolled_back_id.to_string() {
                    break;
                }
            }
        })
        .await;
        assert!(
            rollback_notification.is_err(),
            "rollback must not publish its own notification"
        );

        let mut committed = pool.begin().await.expect("begin commit transaction");
        let committed_id = enqueue_outbox_event(
            &mut committed,
            &campaign_id,
            "test.commit",
            json!({"campaign_id": campaign_id, "case": "commit"}),
        )
        .await
        .expect("enqueue event in commit transaction");
        committed.commit().await.expect("commit outbox event");

        let notification = tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                let notification = listener
                    .recv()
                    .await
                    .expect("receive PostgreSQL notification");
                if notification.payload() == committed_id.to_string() {
                    break notification;
                }
            }
        })
        .await
        .expect("committed event notification should arrive");
        assert_eq!(notification.channel(), OUTBOX_CHANNEL);

        let committed_count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM event_outbox WHERE id = $1")
                .bind(committed_id)
                .fetch_one(&pool)
                .await
                .expect("check committed outbox row");
        assert_eq!(committed_count, 1);

        sqlx::query("DELETE FROM campaigns WHERE id = $1")
            .bind(&campaign_id)
            .execute(&pool)
            .await
            .expect("remove outbox test campaign");
        sqlx::query("DELETE FROM event_outbox WHERE id IN ($1, $2)")
            .bind(rolled_back_id)
            .bind(committed_id)
            .execute(&pool)
            .await
            .expect("remove outbox test events");
    }

    #[tokio::test]
    #[ignore = "requires a migrated PostgreSQL 18 database (run in the postgres CI job)"]
    async fn dispatcher_publishes_committed_events_and_marks_them_dispatched() {
        use super::{PgOutboxDispatcher, PgOutboxEvent};
        use tokio::sync::broadcast;

        let pool = test_pool().await;
        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock")
            .as_nanos();
        let campaign_id = format!("pg4-dispatch-{}-{suffix}", std::process::id());

        sqlx::query("INSERT INTO campaigns (id, name) VALUES ($1, $2)")
            .bind(&campaign_id)
            .bind("PG4 outbox dispatcher test")
            .execute(&pool)
            .await
            .expect("create dispatcher test campaign");

        let mut tx = pool.begin().await.expect("begin outbox transaction");
        let event_id = enqueue_outbox_event(
            &mut tx,
            &campaign_id,
            "test.dispatch",
            json!({"campaign_id": campaign_id, "case": "dispatch"}),
        )
        .await
        .expect("enqueue dispatcher test event");
        tx.commit().await.expect("commit dispatcher test event");

        let (sender, mut receiver) = broadcast::channel::<PgOutboxEvent>(8);
        let dispatcher = PgOutboxDispatcher::new(pool.clone());
        let mut delivered = false;

        // Older pending rows are drained first; the test database is isolated
        // in CI, and the target event is recognized by its stable outbox ID.
        for _ in 0..32 {
            if !dispatcher
                .dispatch_pending_once(&sender)
                .await
                .expect("dispatch pending outbox event")
            {
                break;
            }
            while let Ok(event) = receiver.try_recv() {
                if event.id == event_id {
                    assert_eq!(event.event_type, "test.dispatch");
                    assert!(event.belongs_to_campaign(&campaign_id));
                    let sse = event.to_sse_event().expect("convert event to SSE");
                    let encoded = format!("{sse:?}");
                    assert!(encoded.contains(&event_id.to_string()));
                    delivered = true;
                }
            }
            if delivered {
                break;
            }
        }

        assert!(
            delivered,
            "committed outbox event must reach the dispatcher subscriber"
        );

        let dispatched_at: Option<chrono::DateTime<chrono::Utc>> =
            sqlx::query_scalar("SELECT dispatched_at FROM event_outbox WHERE id = $1")
                .bind(event_id)
                .fetch_one(&pool)
                .await
                .expect("read dispatcher delivery state");
        assert!(
            dispatched_at.is_some(),
            "delivered event must be marked dispatched"
        );

        // Other PostgreSQL integration tests may have independent pending events
        // in the shared CI database. Only assert that this event ID is not replayed.
        let _ = dispatcher
            .dispatch_pending_once(&sender)
            .await
            .expect("dispatch any other pending outbox event");
        while let Ok(event) = receiver.try_recv() {
            assert_ne!(
                event.id, event_id,
                "an already dispatched event must not be published again"
            );
        }

        sqlx::query("DELETE FROM event_outbox WHERE id = $1")
            .bind(event_id)
            .execute(&pool)
            .await
            .expect("remove dispatcher test event");
        sqlx::query("DELETE FROM campaigns WHERE id = $1")
            .bind(&campaign_id)
            .execute(&pool)
            .await
            .expect("remove dispatcher test campaign");
    }

    #[test]
    fn outbox_events_are_scoped_to_their_campaign() {
        let event = super::PgOutboxEvent {
            id: 7,
            event_type: "greeting".to_owned(),
            payload: json!({"campaign_id": "campaign-a"}),
            created_at: chrono::Utc::now(),
        };

        assert!(event.belongs_to_campaign("campaign-a"));
        assert!(!event.belongs_to_campaign("campaign-b"));
    }

    #[test]
    fn session_revocation_is_addressed_only_to_the_matching_session() {
        let event = super::PgOutboxEvent {
            id: 9,
            event_type: "session_revoked".to_owned(),
            payload: super::session_revoked_payload("session-digest-a"),
            created_at: chrono::Utc::now(),
        };

        assert!(event.targets_session("session-digest-a"));
        assert!(!event.targets_session("session-digest-b"));
        assert!(!event.belongs_to_campaign("campaign-a"));
        assert_eq!(
            event.payload,
            json!({
                "target_session_id": "session-digest-a",
                "reason": "replaced"
            })
        );
    }

    #[test]
    fn phase_changed_payload_is_visible_only_to_its_own_campaign() {
        let payload = super::phase_changed_payload("campaign-a", "voting");
        assert_eq!(
            payload,
            json!({"campaign_id": "campaign-a", "phase": "voting"})
        );

        let event = super::PgOutboxEvent {
            id: 8,
            event_type: "phase_changed".to_owned(),
            payload,
            created_at: chrono::Utc::now(),
        };

        assert!(event.belongs_to_campaign("campaign-a"));
        assert!(!event.belongs_to_campaign("campaign-b"));
    }

    #[tokio::test]
    #[ignore = "requires a migrated PostgreSQL 18 database (run in the postgres CI job)"]
    async fn dispatcher_polling_delivers_committed_events_without_notify() {
        use super::{PgOutboxDispatcher, PgOutboxEvent};
        use tokio::sync::broadcast;

        let pool = test_pool().await;
        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock")
            .as_nanos();
        let campaign_id = format!("pg4-poll-{}-{suffix}", std::process::id());
        sqlx::query("INSERT INTO campaigns (id, name) VALUES ($1, $2)")
            .bind(&campaign_id)
            .bind("PG4 outbox polling test")
            .execute(&pool)
            .await
            .expect("create polling test campaign");

        // Deliberately omit pg_notify: only the dispatcher's periodic poll can find this row.
        let event_id: i64 = sqlx::query_scalar(
            "INSERT INTO event_outbox (campaign_id, event_type, payload) \
             VALUES ($1, 'test.poll', $2) RETURNING id",
        )
        .bind(&campaign_id)
        .bind(json!({"campaign_id": campaign_id, "case": "poll"}))
        .fetch_one(&pool)
        .await
        .expect("insert outbox event without notification");

        let (sender, mut receiver) = broadcast::channel::<PgOutboxEvent>(8);
        let dispatcher =
            PgOutboxDispatcher::new(pool.clone()).with_poll_interval(Duration::from_millis(10));
        let task = tokio::spawn(dispatcher.run(sender));
        let delivered = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let event = receiver.recv().await.expect("receive polled outbox event");
                if event.id == event_id {
                    break event;
                }
            }
        })
        .await
        .expect("polling fallback should dispatch an event without NOTIFY");

        assert_eq!(delivered.event_type, "test.poll");
        assert!(delivered.belongs_to_campaign(&campaign_id));
        let dispatched_at = tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                let dispatched_at: Option<chrono::DateTime<chrono::Utc>> =
                    sqlx::query_scalar("SELECT dispatched_at FROM event_outbox WHERE id = $1")
                        .bind(event_id)
                        .fetch_one(&pool)
                        .await
                        .expect("read polled event dispatch state");
                if dispatched_at.is_some() {
                    break dispatched_at;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("dispatcher should mark the broadcast event as dispatched");
        task.abort();
        assert!(dispatched_at.is_some());

        sqlx::query("DELETE FROM event_outbox WHERE id = $1")
            .bind(event_id)
            .execute(&pool)
            .await
            .expect("remove polling test event");
        sqlx::query("DELETE FROM campaigns WHERE id = $1")
            .bind(&campaign_id)
            .execute(&pool)
            .await
            .expect("remove polling test campaign");
    }
}
