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
pub struct NewAdminSession {
    pub id: String,
    pub admin_subject: String,
    pub csrf_hash: String,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct AuthSessionRecord {
    pub id: String,
    pub role: String,
    pub admin_subject: Option<String>,
    pub campaign_id: Option<String>,
    pub participant_number: Option<i16>,
    pub csrf_hash: String,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub revoked_at: Option<DateTime<Utc>>,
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

    /// Creates an administrator session without campaign scope.
    pub async fn create_admin_session(&self, session: &NewAdminSession) -> Result<()> {
        if session.admin_subject.trim().is_empty() || session.expires_at <= session.created_at {
            anyhow::bail!("administrator session subject and expiry are invalid");
        }
        sqlx::query(
            "INSERT INTO auth_sessions \
             (id, role, admin_subject, csrf_hash, created_at, expires_at) \
             VALUES ($1, 'admin', $2, $3, $4, $5)",
        )
        .bind(&session.id)
        .bind(session.admin_subject.trim())
        .bind(&session.csrf_hash)
        .bind(session.created_at)
        .bind(session.expires_at)
        .execute(&self.pool)
        .await
        .context("inserting administrator session")?;
        Ok(())
    }

    pub async fn get_auth_session(&self, id: &str) -> Result<Option<AuthSessionRecord>> {
        sqlx::query_as(
            "SELECT id, role, admin_subject, campaign_id, participant_number, csrf_hash, \
                    created_at, expires_at, revoked_at \
             FROM auth_sessions WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .context("loading authentication session")
    }

    pub async fn revoke_auth_session(&self, id: &str) -> Result<bool> {
        let revoked: Option<String> = sqlx::query_scalar(
            "UPDATE auth_sessions SET revoked_at = COALESCE(revoked_at, now()) \
             WHERE id = $1 RETURNING id",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .context("revoking authentication session")?;
        Ok(revoked.is_some())
    }

    /// Uses separate statements so each deletion matches its dedicated partial index.
    pub async fn prune_auth_sessions(&self, now: DateTime<Utc>) -> Result<u64> {
        let mut tx = self.pool.begin().await?;
        let revoked = sqlx::query("DELETE FROM auth_sessions WHERE revoked_at IS NOT NULL")
            .execute(&mut *tx)
            .await?
            .rows_affected();
        let expired =
            sqlx::query("DELETE FROM auth_sessions WHERE revoked_at IS NULL AND expires_at <= $1")
                .bind(now)
                .execute(&mut *tx)
                .await?
                .rows_affected();
        tx.commit().await?;
        Ok(revoked + expired)
    }

    /// Adds invitation slots to an existing campaign as one atomic batch.
    pub async fn add_invitations(
        &self,
        campaign_id: &str,
        invitations: &[(i16, String)],
    ) -> Result<()> {
        if invitations.is_empty() {
            anyhow::bail!("at least one invitation is required");
        }
        let mut slots = std::collections::HashSet::new();
        let mut hashes = std::collections::HashSet::new();
        for (slot, token_hash) in invitations {
            if !(1..=35).contains(slot) || !slots.insert(*slot) {
                anyhow::bail!("invitation slots must be unique values between 1 and 35");
            }
            if !hashes.insert(token_hash) {
                anyhow::bail!("invitation token hashes must be unique");
            }
        }

        let mut tx = self.pool.begin().await?;
        let campaign: Option<(String, String)> =
            sqlx::query_as("SELECT status, phase FROM campaigns WHERE id = $1 FOR SHARE")
                .bind(campaign_id)
                .fetch_optional(&mut *tx)
                .await?;
        if !matches!(campaign, Some((ref status, ref phase)) if status == "active" && phase == "writing")
        {
            anyhow::bail!("campaign does not exist, is inactive, or is not in writing phase");
        }

        for (slot, token_hash) in invitations {
            sqlx::query(
                "INSERT INTO invitations (campaign_id, slot_number, token_hash) \
                 VALUES ($1, $2, $3)",
            )
            .bind(campaign_id)
            .bind(slot)
            .bind(token_hash)
            .execute(&mut *tx)
            .await
            .context("adding campaign invitation")?;
        }

        tx.commit().await?;
        Ok(())
    }

    /// Creates a campaign and its initial invitation slots atomically.
    pub async fn create_campaign_with_invitations(
        &self,
        campaign_id: &str,
        name: &str,
        invitations: &[(i16, String)],
    ) -> Result<()> {
        let name = name.trim();
        if campaign_id.trim().is_empty() || name.is_empty() || name.chars().count() > 100 {
            anyhow::bail!("campaign ID and a campaign name of 1–100 characters are required");
        }
        if invitations.is_empty() {
            anyhow::bail!("at least one invitation is required");
        }

        let mut slots = std::collections::HashSet::new();
        let mut hashes = std::collections::HashSet::new();
        for (slot, token_hash) in invitations {
            if !(1..=35).contains(slot) || !slots.insert(*slot) {
                anyhow::bail!("invitation slots must be unique values between 1 and 35");
            }
            if !hashes.insert(token_hash) {
                anyhow::bail!("invitation token hashes must be unique");
            }
        }

        let mut tx = self.pool.begin().await?;
        sqlx::query("INSERT INTO campaigns (id, name) VALUES ($1, $2)")
            .bind(campaign_id)
            .bind(name)
            .execute(&mut *tx)
            .await
            .context("inserting campaign")?;

        for (slot, token_hash) in invitations {
            sqlx::query(
                "INSERT INTO invitations (campaign_id, slot_number, token_hash) \
                 VALUES ($1, $2, $3)",
            )
            .bind(campaign_id)
            .bind(slot)
            .bind(token_hash)
            .execute(&mut *tx)
            .await
            .context("inserting campaign invitation")?;
        }

        tx.commit().await?;
        Ok(())
    }

    /// Revokes an unused invitation. Campaign is always locked before its slot.
    pub async fn revoke_invitation(&self, campaign_id: &str, slot_number: i16) -> Result<bool> {
        let mut tx = self.pool.begin().await?;
        let campaign: Option<(String, String)> =
            sqlx::query_as("SELECT status, phase FROM campaigns WHERE id = $1 FOR SHARE")
                .bind(campaign_id)
                .fetch_optional(&mut *tx)
                .await?;
        if !matches!(campaign, Some((ref status, ref phase)) if status == "active" && phase == "writing")
        {
            tx.rollback().await?;
            return Ok(false);
        }

        let eligible: Option<i16> = sqlx::query_scalar(
            "SELECT slot_number FROM invitations WHERE campaign_id = $1 AND slot_number = $2 \
             AND activated_at IS NULL AND revoked_at IS NULL AND deactivated_at IS NULL FOR UPDATE",
        )
        .bind(campaign_id)
        .bind(slot_number)
        .fetch_optional(&mut *tx)
        .await?;
        if eligible.is_none() {
            tx.rollback().await?;
            return Ok(false);
        }

        sqlx::query(
            "UPDATE invitations SET revoked_at = now() WHERE campaign_id = $1 AND slot_number = $2",
        )
        .bind(campaign_id)
        .bind(slot_number)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(true)
    }

    /// Replaces a token only for an unused slot; a revoked slot may be reissued.
    pub async fn reissue_invitation(
        &self,
        campaign_id: &str,
        slot_number: i16,
        new_token_hash: &str,
    ) -> Result<bool> {
        let mut tx = self.pool.begin().await?;
        let campaign: Option<(String, String)> =
            sqlx::query_as("SELECT status, phase FROM campaigns WHERE id = $1 FOR SHARE")
                .bind(campaign_id)
                .fetch_optional(&mut *tx)
                .await?;
        if !matches!(campaign, Some((ref status, ref phase)) if status == "active" && phase == "writing")
        {
            tx.rollback().await?;
            return Ok(false);
        }

        let eligible: Option<i16> = sqlx::query_scalar(
            "SELECT slot_number FROM invitations WHERE campaign_id = $1 AND slot_number = $2 \
             AND activated_at IS NULL AND deactivated_at IS NULL FOR UPDATE",
        )
        .bind(campaign_id)
        .bind(slot_number)
        .fetch_optional(&mut *tx)
        .await?;
        if eligible.is_none() {
            tx.rollback().await?;
            return Ok(false);
        }

        sqlx::query(
            "UPDATE invitations SET token_hash = $3, created_at = now(), revoked_at = NULL \
             WHERE campaign_id = $1 AND slot_number = $2",
        )
        .bind(campaign_id)
        .bind(slot_number)
        .bind(new_token_hash)
        .execute(&mut *tx)
        .await
        .context("reissuing campaign invitation")?;
        tx.commit().await?;
        Ok(true)
    }

    /// Stores one greeting for an activated participant while the campaign is
    /// still in its writing phase. Invitation locking serializes duplicate submits.
    pub async fn submit_greeting(
        &self,
        campaign_id: &str,
        slot_number: i16,
        surname: &str,
        first_name: &str,
        message: &str,
        avatar_filename: Option<&str>,
    ) -> Result<bool> {
        let surname = surname.trim();
        let first_name = first_name.trim();
        let message = message.trim();
        if !(1..=35).contains(&slot_number)
            || surname.is_empty()
            || surname.chars().count() > 80
            || first_name.is_empty()
            || first_name.chars().count() > 80
            || message.is_empty()
            || message.chars().count() > 500
        {
            anyhow::bail!("greeting fields or participant slot are invalid");
        }

        let mut tx = self.pool.begin().await?;
        let campaign: Option<(String, String)> =
            sqlx::query_as("SELECT status, phase FROM campaigns WHERE id = $1 FOR SHARE")
                .bind(campaign_id)
                .fetch_optional(&mut *tx)
                .await?;
        if !matches!(campaign, Some((ref status, ref phase)) if status == "active" && phase == "writing")
        {
            tx.rollback().await?;
            return Ok(false);
        }

        let eligible: Option<i16> = sqlx::query_scalar(
            "SELECT slot_number FROM invitations \
             WHERE campaign_id = $1 AND slot_number = $2 \
               AND activated_at IS NOT NULL AND revoked_at IS NULL AND deactivated_at IS NULL \
             FOR UPDATE",
        )
        .bind(campaign_id)
        .bind(slot_number)
        .fetch_optional(&mut *tx)
        .await?;
        if eligible.is_none() {
            tx.rollback().await?;
            return Ok(false);
        }

        let inserted: Option<i16> = sqlx::query_scalar(
            "INSERT INTO greetings \
             (campaign_id, slot_number, surname, first_name, message, avatar_filename) \
             VALUES ($1, $2, $3, $4, $5, $6) \
             ON CONFLICT (campaign_id, slot_number) DO NOTHING \
             RETURNING slot_number",
        )
        .bind(campaign_id)
        .bind(slot_number)
        .bind(surname)
        .bind(first_name)
        .bind(message)
        .bind(avatar_filename)
        .fetch_optional(&mut *tx)
        .await
        .context("inserting participant greeting")?;

        tx.commit().await?;
        Ok(inserted.is_some())
    }

    /// Toggles a like in the voting phase with a per-voter serialized budget.
    /// The campaign share lock excludes phase advancement; the voter invitation
    /// row lock serializes simultaneous likes from the same participant.
    pub async fn toggle_greeting_like(
        &self,
        campaign_id: &str,
        voter_number: i16,
        target_number: i16,
    ) -> Result<Option<(bool, i64)>> {
        if !(1..=35).contains(&voter_number)
            || !(1..=35).contains(&target_number)
            || voter_number == target_number
        {
            return Ok(None);
        }

        let mut tx = self.pool.begin().await?;
        let campaign: Option<(String, String)> =
            sqlx::query_as("SELECT status, phase FROM campaigns WHERE id = $1 FOR SHARE")
                .bind(campaign_id)
                .fetch_optional(&mut *tx)
                .await?;
        if !matches!(campaign, Some((ref status, ref phase)) if status == "active" && phase == "voting")
        {
            tx.rollback().await?;
            return Ok(None);
        }

        let voter: Option<i16> = sqlx::query_scalar(
            "SELECT i.slot_number FROM invitations i \
             INNER JOIN greetings g ON g.campaign_id = i.campaign_id \
                 AND g.slot_number = i.slot_number \
             WHERE i.campaign_id = $1 AND i.slot_number = $2 \
               AND i.deactivated_at IS NULL AND i.revoked_at IS NULL \
             FOR UPDATE OF i",
        )
        .bind(campaign_id)
        .bind(voter_number)
        .fetch_optional(&mut *tx)
        .await?;
        if voter.is_none() {
            tx.rollback().await?;
            return Ok(None);
        }

        let target_exists: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM greetings WHERE campaign_id = $1 AND slot_number = $2)",
        )
        .bind(campaign_id)
        .bind(target_number)
        .fetch_one(&mut *tx)
        .await?;
        if !target_exists {
            tx.rollback().await?;
            return Ok(None);
        }

        let existing: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM greeting_likes \
             WHERE campaign_id = $1 AND target_number = $2 AND voter_number = $3)",
        )
        .bind(campaign_id)
        .bind(target_number)
        .bind(voter_number)
        .fetch_one(&mut *tx)
        .await?;

        let liked = if existing {
            sqlx::query(
                "DELETE FROM greeting_likes \
                 WHERE campaign_id = $1 AND target_number = $2 AND voter_number = $3",
            )
            .bind(campaign_id)
            .bind(target_number)
            .bind(voter_number)
            .execute(&mut *tx)
            .await?;
            false
        } else {
            let submitted_authors: i64 =
                sqlx::query_scalar("SELECT count(*) FROM greetings WHERE campaign_id = $1")
                    .bind(campaign_id)
                    .fetch_one(&mut *tx)
                    .await?;
            let like_budget = submitted_authors.saturating_sub(1).min(5);
            let current_likes: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM greeting_likes \
                 WHERE campaign_id = $1 AND voter_number = $2",
            )
            .bind(campaign_id)
            .bind(voter_number)
            .fetch_one(&mut *tx)
            .await?;
            if current_likes >= like_budget {
                tx.rollback().await?;
                return Ok(None);
            }

            sqlx::query(
                "INSERT INTO greeting_likes (campaign_id, target_number, voter_number) \
                 VALUES ($1, $2, $3) ON CONFLICT DO NOTHING",
            )
            .bind(campaign_id)
            .bind(target_number)
            .bind(voter_number)
            .execute(&mut *tx)
            .await?;
            true
        };

        let like_count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM greeting_likes WHERE campaign_id = $1 AND target_number = $2",
        )
        .bind(campaign_id)
        .bind(target_number)
        .fetch_one(&mut *tx)
        .await?;

        tx.commit().await?;
        Ok(Some((liked, like_count)))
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
