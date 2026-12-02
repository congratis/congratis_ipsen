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
        self.payload
            .get("campaign_id")
            .and_then(Value::as_str)
            == Some(campaign_id)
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
        let mut listener = PgListener::connect_with(&self.pool)
            .await
            .context("connecting PostgreSQL outbox listener")?;
        listener
            .listen(OUTBOX_CHANNEL)
            .await
            .context("subscribing to PostgreSQL outbox notifications")?;

        let mut poll = tokio::time::interval(self.poll_interval);
        loop {
            tokio::select! {
                _ = poll.tick() => {}
                notification = listener.recv() => {
                    if let Err(error) = notification {
                        tracing::warn!(?error, "PostgreSQL outbox listener receive failed; periodic polling remains active");
                    }
                }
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
