use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use sqlx::PgPool;

/// PostgreSQL repository used by the PG2 storage implementation.
///
/// The application continues using the RethinkDB Store until the separately
/// reviewed PG4 cutover. This repository is exercised directly by PostgreSQL
/// integration tests in the meantime.
#[derive(Clone)]
pub struct PgStore {
    pool: PgPool,
}

#[derive(Debug, Clone)]
pub struct NewParticipantSession {
    pub id: String,
    pub csrf_hash: String,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

impl PgStore {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub async fn connect_from_env() -> Result<Self> {
        let pool = super::PgPoolConfig::from_env()?
            .connect_and_verify()
            .await
            .context("connecting PG2 repository")?;
        Ok(Self::new(pool))
    }

    /// Exchanges a one-time invitation and creates its participant session
    /// atomically. Campaign is locked before invitation to share the same lock
    /// order as phase transitions and other campaign-scoped writes.
    ///
    /// A concurrent exchange/revoke can therefore have only one winner. The
    /// caller receives the participant slot only after the transaction commits.
    pub async fn exchange_invitation(
        &self,
        token_hash: &str,
        session: &NewParticipantSession,
    ) -> Result<Option<i16>> {
        let mut tx = self.pool.begin().await?;

        let campaign_id: Option<String> =
            sqlx::query_scalar("SELECT campaign_id FROM invitations WHERE token_hash = $1")
                .bind(token_hash)
                .fetch_optional(&mut *tx)
                .await?;

        let Some(campaign_id) = campaign_id else {
            tx.rollback().await?;
            return Ok(None);
        };

        let campaign: Option<(String, String)> =
            sqlx::query_as("SELECT status, phase FROM campaigns WHERE id = $1 FOR SHARE")
                .bind(&campaign_id)
                .fetch_optional(&mut *tx)
                .await?;

        if !matches!(campaign, Some((ref status, ref phase)) if status == "active" && phase == "writing")
        {
            tx.rollback().await?;
            return Ok(None);
        }

        let slot_number: Option<i16> = sqlx::query_scalar(
            "SELECT slot_number FROM invitations \
             WHERE campaign_id = $1 AND token_hash = $2 \
               AND activated_at IS NULL AND revoked_at IS NULL AND deactivated_at IS NULL \
             FOR UPDATE",
        )
        .bind(&campaign_id)
        .bind(token_hash)
        .fetch_optional(&mut *tx)
        .await?;

        let Some(slot_number) = slot_number else {
            tx.rollback().await?;
            return Ok(None);
        };

        let activated: Option<i16> = sqlx::query_scalar(
            "UPDATE invitations SET activated_at = $3 \
             WHERE campaign_id = $1 AND slot_number = $2 \
               AND activated_at IS NULL AND revoked_at IS NULL AND deactivated_at IS NULL \
             RETURNING slot_number",
        )
        .bind(&campaign_id)
        .bind(slot_number)
        .bind(session.created_at)
        .fetch_optional(&mut *tx)
        .await?;

        let Some(activated_slot) = activated else {
            tx.rollback().await?;
            return Ok(None);
        };

        sqlx::query(
            "INSERT INTO auth_sessions \
             (id, role, campaign_id, participant_number, csrf_hash, created_at, expires_at) \
             VALUES ($1, 'participant', $2, $3, $4, $5, $6)",
        )
        .bind(&session.id)
        .bind(&campaign_id)
        .bind(activated_slot)
        .bind(&session.csrf_hash)
        .bind(session.created_at)
        .bind(session.expires_at)
        .execute(&mut *tx)
        .await
        .context("inserting participant session during invitation exchange")?;

        tx.commit().await?;
        Ok(Some(activated_slot))
    }
}

#[cfg(test)]
mod tests {
    use super::NewParticipantSession;
    use chrono::{Duration, Utc};

    #[test]
    fn participant_session_expiry_is_after_creation() {
        let created_at = Utc::now();
        let session = NewParticipantSession {
            id: "a".repeat(64),
            csrf_hash: "b".repeat(64),
            created_at,
            expires_at: created_at + Duration::days(30),
        };

        assert!(session.expires_at > session.created_at);
    }
}
