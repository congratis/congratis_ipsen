use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use congratis_domain::{plan_advance, PhaseAdvanceError};
use sqlx::PgPool;

pub const LEGACY_CAMPAIGN_ID: &str = "legacy-default";

/// A new activation is allowed only while collecting greetings; an activated
/// participant may re-enter for the lifetime of an active campaign.
pub fn may_exchange(status: &str, phase: &str, already_activated: bool) -> bool {
    status == "active" && (phase == "writing" || already_activated)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToggleGreetingLikeOutcome {
    Updated { liked: bool, like_count: i64 },
    VotingUnavailable,
    LikeLimitReached,
    GreetingUnavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdvanceCampaignPhaseOutcome {
    Advanced {
        previous: &'static str,
        phase: &'static str,
    },
    NotFound,
    Inactive,
    Rejected(PhaseAdvanceError),
}

/// PostgreSQL repository used by the application runtime.

#[derive(Clone)]
pub struct PgStore {
    pool: PgPool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Principal {
    Admin { subject: String },
    Participant { campaign_id: String, slot: i16 },
}

impl Principal {
    pub fn campaign_scope(&self) -> &str {
        match self {
            Self::Admin { .. } => LEGACY_CAMPAIGN_ID,
            Self::Participant { campaign_id, .. } => campaign_id,
        }
    }

    pub fn is_admin(&self) -> bool {
        matches!(self, Self::Admin { .. })
    }

    pub fn participant_slot(&self) -> Option<i16> {
        match self {
            Self::Admin { .. } => None,
            Self::Participant { slot, .. } => Some(*slot),
        }
    }

    pub fn participant_campaign_id(&self) -> Option<&str> {
        match self {
            Self::Admin { .. } => None,
            Self::Participant { campaign_id, .. } => Some(campaign_id),
        }
    }

    pub fn subject_id(&self) -> String {
        match self {
            Self::Admin { subject } => subject.clone(),
            Self::Participant { slot, .. } => slot.to_string(),
        }
    }

    pub fn role(&self) -> &'static str {
        match self {
            Self::Admin { .. } => "admin",
            Self::Participant { .. } => "participant",
        }
    }
}

#[derive(Debug, Clone)]
pub struct AuthSession {
    pub id: String,
    pub principal: Principal,
    pub csrf_hash: String,
    pub created_at: i64,
    pub expires_at: i64,
    pub revoked: bool,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ParticipantSummary {
    pub ornament_number: i16,
    pub activated: bool,
    pub submitted: bool,
    pub revoked: bool,
    pub display_name: Option<String>,
    pub surname: Option<String>,
    pub first_name: Option<String>,
    pub avatar_filename: Option<String>,
    pub created_at: i64,
    pub used_at: Option<i64>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub like_count: usize,
}

fn is_zero(value: &usize) -> bool {
    *value == 0
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct LinkRecord {
    pub slot_number: i16,
    pub token_hash: String,
    pub token_epoch: i32,
    pub activated: bool,
    pub submitted: bool,
    pub revoked: bool,
    pub surname: Option<String>,
    pub first_name: Option<String>,
    pub avatar_filename: Option<String>,
    pub created_at: DateTime<Utc>,
    pub activated_at: Option<DateTime<Utc>>,
    pub entry_count: i32,
    pub last_entry_at: Option<DateTime<Utc>>,
    pub likes_given: i64,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct CampaignListItem {
    pub id: String,
    pub name: String,
    pub status: String,
    pub phase: String,
    pub created_at: DateTime<Utc>,
    pub participant_count: i64,
    pub submitted_count: i64,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct InvitationRecord {
    pub slot_number: i16,
    pub created_at: DateTime<Utc>,
    pub activated_at: Option<DateTime<Utc>>,
    pub revoked_at: Option<DateTime<Utc>>,
    pub deactivated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct GreetingRecord {
    pub id: String,
    pub slot_number: i16,
    pub surname: String,
    pub first_name: String,
    pub message: String,
    pub avatar_filename: Option<String>,
    pub submitted_at: DateTime<Utc>,
    pub like_count: i64,
    pub liked_by_me: bool,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct GreetingActivityRecord {
    pub slot_number: i16,
    pub surname: String,
    pub first_name: String,
    pub avatar_filename: Option<String>,
    pub submitted_at: DateTime<Utc>,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ParticipantRecord {
    pub slot_number: i16,
    pub activated: bool,
    pub submitted: bool,
    pub revoked: bool,
    pub deactivated: bool,
    pub surname: Option<String>,
    pub first_name: Option<String>,
    pub avatar_filename: Option<String>,
    pub created_at: DateTime<Utc>,
    pub used_at: Option<DateTime<Utc>>,
    pub like_count: i64,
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

    pub fn pool(&self) -> PgPool {
        self.pool.clone()
    }

    pub async fn connect_from_env() -> Result<Self> {
        let pool = super::PgPoolConfig::from_env()?
            .connect_and_verify()
            .await
            .context("connecting PostgreSQL repository")?;
        Ok(Self::new(pool))
    }

    pub async fn create_campaign(&self, campaign_id: &str, name: &str) -> Result<()> {
        let name = name.trim();
        if campaign_id.trim().is_empty() || name.is_empty() || name.chars().count() > 100 {
            anyhow::bail!("campaign ID and a campaign name of 1–100 characters are required");
        }
        sqlx::query("INSERT INTO campaigns (id, name) VALUES ($1, $2)")
            .bind(campaign_id)
            .bind(name)
            .execute(&self.pool)
            .await
            .context("creating campaign")?;
        Ok(())
    }

    pub async fn ping(&self) -> Result<()> {
        let _: i32 = sqlx::query_scalar("SELECT 1")
            .fetch_one(&self.pool)
            .await
            .context("checking PostgreSQL connectivity")?;
        Ok(())
    }

    pub async fn list_greetings(&self) -> Result<Vec<GreetingRecord>> {
        self.list_campaign_greetings(LEGACY_CAMPAIGN_ID, None).await
    }

    pub async fn list_participants(&self) -> Result<Vec<ParticipantSummary>> {
        self.list_campaign_participants(LEGACY_CAMPAIGN_ID).await
    }

    pub async fn list_campaigns(&self) -> Result<Vec<CampaignListItem>> {
        sqlx::query_as(
            "SELECT c.id, c.name, c.status, c.phase, c.created_at, \
                    (SELECT count(*) FROM invitations i WHERE i.campaign_id = c.id) AS participant_count, \
                    (SELECT count(*) FROM greetings g WHERE g.campaign_id = c.id) AS submitted_count \
             FROM campaigns c ORDER BY c.created_at DESC, c.name ASC",
        )
        .fetch_all(&self.pool)
        .await
        .context("listing campaigns")
    }

    pub async fn get_campaign(&self, campaign_id: &str) -> Result<Option<CampaignListItem>> {
        sqlx::query_as(
            "SELECT c.id, c.name, c.status, c.phase, c.created_at, \
                    (SELECT count(*) FROM invitations i WHERE i.campaign_id = c.id) AS participant_count, \
                    (SELECT count(*) FROM greetings g WHERE g.campaign_id = c.id) AS submitted_count \
             FROM campaigns c WHERE c.id = $1",
        )
        .bind(campaign_id)
        .fetch_optional(&self.pool)
        .await
        .context("loading campaign")
    }

    /// Advances exactly one campaign phase and commits its cleanup and realtime
    /// event atomically. The campaign row is the serialization point shared with
    /// greeting submissions and voting operations.
    pub async fn advance_campaign_phase(
        &self,
        campaign_id: &str,
        expected_phase: &str,
    ) -> Result<AdvanceCampaignPhaseOutcome> {
        let mut tx = self.pool.begin().await?;
        let campaign: Option<(String, String)> =
            sqlx::query_as("SELECT status, phase FROM campaigns WHERE id = $1 FOR UPDATE")
                .bind(campaign_id)
                .fetch_optional(&mut *tx)
                .await
                .context("locking campaign for phase advance")?;

        let Some((status, current_phase)) = campaign else {
            tx.rollback().await?;
            return Ok(AdvanceCampaignPhaseOutcome::NotFound);
        };
        if status != "active" {
            tx.rollback().await?;
            return Ok(AdvanceCampaignPhaseOutcome::Inactive);
        }

        let submitted: i64 =
            sqlx::query_scalar("SELECT count(*) FROM greetings WHERE campaign_id = $1")
                .bind(campaign_id)
                .fetch_one(&mut *tx)
                .await
                .context("counting submitted greetings for phase advance")?;
        let submitted =
            usize::try_from(submitted).context("submitted greeting count does not fit usize")?;

        let next_phase = match plan_advance(&current_phase, expected_phase, submitted) {
            Ok(phase) => phase,
            Err(error) => {
                tx.rollback().await?;
                return Ok(AdvanceCampaignPhaseOutcome::Rejected(error));
            }
        };

        if current_phase == "writing" {
            sqlx::query(
                "UPDATE invitations AS i SET deactivated_at = COALESCE(i.deactivated_at, now()) \
                 WHERE i.campaign_id = $1 AND i.revoked_at IS NULL \
                   AND i.deactivated_at IS NULL \
                   AND NOT EXISTS (SELECT 1 FROM greetings g \
                                   WHERE g.campaign_id = i.campaign_id \
                                     AND g.slot_number = i.slot_number)",
            )
            .bind(campaign_id)
            .execute(&mut *tx)
            .await
            .context("deactivating invitations without submitted greetings")?;

            sqlx::query(
                "UPDATE auth_sessions AS s SET revoked_at = COALESCE(s.revoked_at, now()) \
                 WHERE s.campaign_id = $1 AND s.role = 'participant' AND s.revoked_at IS NULL \
                   AND NOT EXISTS (SELECT 1 FROM greetings g \
                                   WHERE g.campaign_id = s.campaign_id \
                                     AND g.slot_number = s.participant_number)",
            )
            .bind(campaign_id)
            .execute(&mut *tx)
            .await
            .context("revoking sessions for participants without greetings")?;
        }

        sqlx::query("UPDATE campaigns SET phase = $2, updated_at = now() WHERE id = $1")
            .bind(campaign_id)
            .bind(next_phase)
            .execute(&mut *tx)
            .await
            .context("persisting campaign phase advance")?;

        super::outbox::enqueue_outbox_event(
            &mut tx,
            campaign_id,
            "phase_changed",
            super::outbox::phase_changed_payload(campaign_id, next_phase),
        )
        .await
        .context("enqueueing campaign phase change")?;

        tx.commit()
            .await
            .context("committing campaign phase advance")?;
        Ok(AdvanceCampaignPhaseOutcome::Advanced {
            previous: if current_phase == "writing" {
                "writing"
            } else {
                "voting"
            },
            phase: next_phase,
        })
    }

    /// A text-free projection for the participant activity feed.
    pub async fn list_campaign_activity(
        &self,
        campaign_id: &str,
    ) -> Result<Vec<GreetingActivityRecord>> {
        sqlx::query_as(
            "SELECT slot_number, surname, first_name, avatar_filename, submitted_at \
             FROM greetings WHERE campaign_id = $1 ORDER BY submitted_at DESC, slot_number DESC",
        )
        .bind(campaign_id)
        .fetch_all(&self.pool)
        .await
        .context("listing campaign greeting activity")
    }

    pub async fn list_campaign_greetings(
        &self,
        campaign_id: &str,
        viewer_number: Option<i16>,
    ) -> Result<Vec<GreetingRecord>> {
        sqlx::query_as(
            "SELECT g.id::text AS id, g.slot_number, g.surname, g.first_name, g.message, g.avatar_filename, \
                    g.submitted_at, count(gl.voter_number)::bigint AS like_count, \
                    COALESCE(bool_or(gl.voter_number = $2), false) AS liked_by_me \
             FROM greetings g \
             LEFT JOIN greeting_likes gl \
               ON gl.campaign_id = g.campaign_id AND gl.target_number = g.slot_number \
             WHERE g.campaign_id = $1 \
             GROUP BY g.campaign_id, g.slot_number \
             ORDER BY g.slot_number",
        )
        .bind(campaign_id)
        .bind(viewer_number)
        .fetch_all(&self.pool)
        .await
        .context("listing campaign greetings")
    }

    pub async fn greeting_slot_by_public_id(
        &self,
        campaign_id: &str,
        public_id: &str,
    ) -> Result<Option<i16>> {
        sqlx::query_scalar(
            "SELECT slot_number FROM greetings WHERE campaign_id = $1 AND id::text = $2",
        )
        .bind(campaign_id)
        .bind(public_id)
        .fetch_optional(&self.pool)
        .await
        .context("resolving public greeting identifier")
    }

    pub async fn list_campaign_invitations(
        &self,
        campaign_id: &str,
    ) -> Result<Vec<InvitationRecord>> {
        sqlx::query_as(
            "SELECT slot_number, created_at, activated_at, revoked_at, deactivated_at \
             FROM invitations WHERE campaign_id = $1 ORDER BY slot_number",
        )
        .bind(campaign_id)
        .fetch_all(&self.pool)
        .await
        .context("listing campaign invitations")
    }

    pub async fn list_campaign_participant_records(
        &self,
        campaign_id: &str,
    ) -> Result<Vec<ParticipantRecord>> {
        sqlx::query_as(
            "SELECT i.slot_number, (i.activated_at IS NOT NULL) AS activated, \
                    (g.slot_number IS NOT NULL) AS submitted, \
                    (i.revoked_at IS NOT NULL) AS revoked, \
                    (i.deactivated_at IS NOT NULL) AS deactivated, \
                    g.surname, g.first_name, g.avatar_filename, i.created_at, \
                    g.submitted_at AS used_at, \
                    (SELECT count(*) FROM greeting_likes gl \
                     WHERE gl.campaign_id = i.campaign_id AND gl.target_number = i.slot_number) AS like_count \
             FROM invitations i \
             LEFT JOIN greetings g ON g.campaign_id = i.campaign_id AND g.slot_number = i.slot_number \
             WHERE i.campaign_id = $1 ORDER BY i.slot_number",
        )
        .bind(campaign_id)
        .fetch_all(&self.pool)
        .await
        .context("listing campaign participants")
    }

    /// Converts normalized invitation/greeting rows to the API's participant read model.
    pub async fn list_campaign_participants(
        &self,
        campaign_id: &str,
    ) -> Result<Vec<ParticipantSummary>> {
        Ok(self
            .list_campaign_participant_records(campaign_id)
            .await?
            .into_iter()
            .map(|record| ParticipantSummary {
                ornament_number: record.slot_number,
                activated: record.activated,
                submitted: record.submitted,
                revoked: record.revoked || record.deactivated,
                display_name: match (record.surname.as_deref(), record.first_name.as_deref()) {
                    (Some(surname), Some(first_name)) => Some(format!("{surname} {first_name}")),
                    _ => None,
                },
                surname: record.surname,
                first_name: record.first_name,
                avatar_filename: record.avatar_filename,
                created_at: record.created_at.timestamp(),
                used_at: record.used_at.map(|value| value.timestamp()),
                like_count: usize::try_from(record.like_count).unwrap_or(usize::MAX),
            })
            .collect())
    }

    /// Админская проекция для страницы «Ссылки»: все участники кампании на любой
    /// фазе, со счётчиками входов и поставленных лайков.
    pub async fn list_campaign_link_records(&self, campaign_id: &str) -> Result<Vec<LinkRecord>> {
        sqlx::query_as(
            "SELECT i.slot_number, i.token_hash, i.token_epoch, \
                    (i.activated_at IS NOT NULL) AS activated, \
                    (g.slot_number IS NOT NULL) AS submitted, \
                    (i.revoked_at IS NOT NULL OR i.deactivated_at IS NOT NULL) AS revoked, \
                    g.surname, g.first_name, g.avatar_filename, \
                    i.created_at, i.activated_at, i.entry_count, i.last_entry_at, \
                    (SELECT count(*) FROM greeting_likes gl \
                     WHERE gl.campaign_id = i.campaign_id AND gl.voter_number = i.slot_number) AS likes_given \
             FROM invitations i \
             LEFT JOIN greetings g ON g.campaign_id = i.campaign_id AND g.slot_number = i.slot_number \
             WHERE i.campaign_id = $1 ORDER BY i.slot_number",
        )
        .bind(campaign_id)
        .fetch_all(&self.pool)
        .await
        .context("listing campaign invitation links")
    }

    pub async fn list_campaign_slots(&self, campaign_id: &str) -> Result<Vec<i16>> {
        Ok(self
            .list_campaign_invitations(campaign_id)
            .await?
            .into_iter()
            .map(|invitation| invitation.slot_number)
            .collect())
    }

    /// Creates the protected legacy campaign and its initial invitations atomically.
    pub async fn create_legacy_campaign_with_invitations(
        &self,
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
        sqlx::query("INSERT INTO campaigns (id, name) VALUES ($1, $2) ON CONFLICT (id) DO NOTHING")
            .bind(LEGACY_CAMPAIGN_ID)
            .bind("Существующая кампания")
            .execute(&mut *tx)
            .await?;
        let state: Option<(String, String)> =
            sqlx::query_as("SELECT status, phase FROM campaigns WHERE id = $1 FOR UPDATE")
                .bind(LEGACY_CAMPAIGN_ID)
                .fetch_optional(&mut *tx)
                .await?;
        if !matches!(state, Some((ref status, ref phase)) if status == "active" && phase == "writing")
        {
            anyhow::bail!("legacy campaign is not active in writing phase");
        }
        let existing: i64 =
            sqlx::query_scalar("SELECT count(*) FROM invitations WHERE campaign_id = $1")
                .bind(LEGACY_CAMPAIGN_ID)
                .fetch_one(&mut *tx)
                .await?;
        if existing > 0 {
            anyhow::bail!("ornaments table is not empty; refusing to overwrite invitations");
        }
        for (slot, token_hash) in invitations {
            sqlx::query(
                "INSERT INTO invitations (campaign_id, slot_number, token_hash) VALUES ($1, $2, $3)",
            )
            .bind(LEGACY_CAMPAIGN_ID)
            .bind(slot)
            .bind(token_hash)
            .execute(&mut *tx)
            .await
            .context("creating legacy campaign invitation")?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Marks a campaign as deleting and snapshots avatar files before any cascade.
    /// Filesystem cleanup is performed by the caller; finalization is retryable.
    pub async fn prepare_campaign_deletion(
        &self,
        campaign_id: &str,
        confirmation: &str,
    ) -> Result<Option<Vec<String>>> {
        if campaign_id == LEGACY_CAMPAIGN_ID {
            anyhow::bail!("the legacy default campaign cannot be deleted");
        }
        let mut tx = self.pool.begin().await?;
        let campaign: Option<(String, String, Option<Vec<String>>)> = sqlx::query_as(
            "SELECT name, status, deletion_avatar_filenames FROM campaigns WHERE id = $1 FOR UPDATE",
        )
        .bind(campaign_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((name, status, saved_filenames)) = campaign else {
            tx.rollback().await?;
            return Ok(None);
        };
        if name != confirmation {
            anyhow::bail!("campaign deletion confirmation does not match its name");
        }

        let filenames = if status == "deleting" {
            saved_filenames.unwrap_or_default()
        } else {
            let filenames: Vec<String> = sqlx::query_scalar(
                "SELECT avatar_filename FROM greetings \
                 WHERE campaign_id = $1 AND avatar_filename IS NOT NULL ORDER BY slot_number",
            )
            .bind(campaign_id)
            .fetch_all(&mut *tx)
            .await?;
            sqlx::query(
                "UPDATE campaigns SET status = 'deleting', updated_at = now(), \
                 deletion_avatar_filenames = $2 WHERE id = $1",
            )
            .bind(campaign_id)
            .bind(&filenames)
            .execute(&mut *tx)
            .await?;
            filenames
        };

        tx.commit().await?;
        Ok(Some(filenames))
    }

    pub async fn finalize_campaign_deletion(&self, campaign_id: &str) -> Result<bool> {
        if campaign_id == LEGACY_CAMPAIGN_ID {
            anyhow::bail!("the legacy default campaign cannot be deleted");
        }
        let deleted: Option<String> = sqlx::query_scalar(
            "DELETE FROM campaigns WHERE id = $1 AND status = 'deleting' RETURNING id",
        )
        .bind(campaign_id)
        .fetch_optional(&self.pool)
        .await
        .context("finalizing campaign deletion")?;
        Ok(deleted.is_some())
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

    /// Re-checks session validity after an SSE receiver has subscribed.
    pub async fn is_auth_session_active(&self, id: &str) -> Result<bool> {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM auth_sessions \
             WHERE id = $1 AND revoked_at IS NULL AND expires_at > now())",
        )
        .bind(id)
        .fetch_one(&self.pool)
        .await
        .context("checking active authentication session")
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

    pub async fn get_app_auth_session(&self, id: &str) -> Result<Option<AuthSession>> {
        let record = self.get_auth_session(id).await?;
        record
            .map(|record| {
                let principal = match record.role.as_str() {
                    "admin" => match (
                        record.admin_subject,
                        record.campaign_id,
                        record.participant_number,
                    ) {
                        (Some(subject), None, None) => Principal::Admin { subject },
                        _ => anyhow::bail!("invalid administrator session principal"),
                    },
                    "participant" => match (
                        record.admin_subject,
                        record.campaign_id,
                        record.participant_number,
                    ) {
                        (None, Some(campaign_id), Some(slot)) => {
                            Principal::Participant { campaign_id, slot }
                        }
                        _ => anyhow::bail!("invalid participant session principal"),
                    },
                    role => anyhow::bail!("unknown authentication session role: {role}"),
                };
                Ok(AuthSession {
                    id: record.id,
                    principal,
                    csrf_hash: record.csrf_hash,
                    created_at: record.created_at.timestamp(),
                    expires_at: record.expires_at.timestamp(),
                    revoked: record.revoked_at.is_some(),
                })
            })
            .transpose()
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

    /// Replaces an invitation token for any active campaign phase. Reissuing an
    /// activated invitation is the administrator's emergency recovery path.
    /// Campaign is locked before the invitation to preserve the global lock order.
    pub async fn reissue_invitation(
        &self,
        campaign_id: &str,
        slot_number: i16,
        new_token_hash: &str,
    ) -> Result<bool> {
        let hash = new_token_hash.to_owned();
        Ok(self
            .reissue_invitation_inner(campaign_id, slot_number, false, move |_| hash)
            .await?
            .is_some())
    }

    /// Reissues a derivable invitation: bumps `token_epoch` and stores the hash
    /// computed by `hash_for_epoch`. Returns the new epoch, `None` if not eligible.
    pub async fn reissue_invitation_with_epoch(
        &self,
        campaign_id: &str,
        slot_number: i16,
        hash_for_epoch: impl FnOnce(i32) -> String,
    ) -> Result<Option<i32>> {
        self.reissue_invitation_inner(campaign_id, slot_number, true, hash_for_epoch)
            .await
    }

    async fn reissue_invitation_inner(
        &self,
        campaign_id: &str,
        slot_number: i16,
        bump_epoch: bool,
        hash_for_epoch: impl FnOnce(i32) -> String,
    ) -> Result<Option<i32>> {
        let mut tx = self.pool.begin().await?;
        let status: Option<String> =
            sqlx::query_scalar("SELECT status FROM campaigns WHERE id = $1 FOR SHARE")
                .bind(campaign_id)
                .fetch_optional(&mut *tx)
                .await?;
        if status.as_deref() != Some("active") {
            tx.rollback().await?;
            return Ok(None);
        }

        let current_epoch: Option<i32> = sqlx::query_scalar(
            "SELECT token_epoch FROM invitations WHERE campaign_id = $1 AND slot_number = $2 \
             AND deactivated_at IS NULL FOR UPDATE",
        )
        .bind(campaign_id)
        .bind(slot_number)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(current_epoch) = current_epoch else {
            tx.rollback().await?;
            return Ok(None);
        };
        let epoch = if bump_epoch {
            current_epoch
                .checked_add(1)
                .ok_or_else(|| anyhow::anyhow!("invitation token epoch exhausted"))?
        } else {
            current_epoch
        };
        let new_token_hash = hash_for_epoch(epoch);

        sqlx::query(
            "UPDATE invitations SET token_hash = $3, token_epoch = $4, \
             created_at = CASE WHEN activated_at IS NULL THEN now() ELSE created_at END, \
             revoked_at = NULL WHERE campaign_id = $1 AND slot_number = $2",
        )
        .bind(campaign_id)
        .bind(slot_number)
        .bind(&new_token_hash)
        .bind(epoch)
        .execute(&mut *tx)
        .await
        .context("reissuing campaign invitation")?;

        sqlx::query(
            "UPDATE auth_sessions SET revoked_at = now() \
             WHERE campaign_id = $1 AND participant_number = $2 AND revoked_at IS NULL",
        )
        .bind(campaign_id)
        .bind(slot_number)
        .execute(&mut *tx)
        .await
        .context("revoking participant sessions after invitation reissue")?;

        tx.commit().await?;
        Ok(Some(epoch))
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

        if inserted.is_some() {
            // Realtime is only a submission signal. Greeting content and author
            // details are private during writing and must never enter the event.
            let payload = serde_json::json!({
                "campaign_id": campaign_id,
                "ornament_number": slot_number,
            });
            super::outbox::enqueue_outbox_event(
                &mut tx,
                campaign_id,
                "greeting_submitted",
                payload,
            )
            .await?;
        }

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
    ) -> Result<ToggleGreetingLikeOutcome> {
        if !(1..=35).contains(&voter_number)
            || !(1..=35).contains(&target_number)
            || voter_number == target_number
        {
            return Ok(ToggleGreetingLikeOutcome::GreetingUnavailable);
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
            return Ok(ToggleGreetingLikeOutcome::VotingUnavailable);
        }

        let voter: Option<i16> = sqlx::query_scalar(
            "SELECT i.slot_number FROM invitations i \
             INNER JOIN greetings g ON g.campaign_id = i.campaign_id \
                 AND g.slot_number = i.slot_number \
             WHERE i.campaign_id = $1 AND i.slot_number = $2 \
               AND i.activated_at IS NOT NULL \
               AND i.deactivated_at IS NULL AND i.revoked_at IS NULL \
             FOR UPDATE OF i",
        )
        .bind(campaign_id)
        .bind(voter_number)
        .fetch_optional(&mut *tx)
        .await?;
        if voter.is_none() {
            tx.rollback().await?;
            return Ok(ToggleGreetingLikeOutcome::GreetingUnavailable);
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
            return Ok(ToggleGreetingLikeOutcome::GreetingUnavailable);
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
            let like_budget = congratis_domain::voting_like_limit(
                usize::try_from(submitted_authors).unwrap_or(usize::MAX),
            );
            let current_likes: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM greeting_likes \
                 WHERE campaign_id = $1 AND voter_number = $2",
            )
            .bind(campaign_id)
            .bind(voter_number)
            .fetch_one(&mut *tx)
            .await?;
            if usize::try_from(current_likes).unwrap_or(usize::MAX) >= like_budget {
                tx.rollback().await?;
                return Ok(ToggleGreetingLikeOutcome::LikeLimitReached);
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
        Ok(ToggleGreetingLikeOutcome::Updated { liked, like_count })
    }

    /// Exchanges a reusable invitation and rotates the participant's active session.
    /// Campaign is locked before invitation to preserve the lock order shared with
    /// phase transitions and campaign-scoped writes.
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

        let row: Option<(i16, bool)> = sqlx::query_as(
            "SELECT slot_number, activated_at IS NOT NULL FROM invitations \
             WHERE campaign_id = $1 AND token_hash = $2 \
               AND revoked_at IS NULL AND deactivated_at IS NULL \
             FOR UPDATE",
        )
        .bind(&campaign_id)
        .bind(token_hash)
        .fetch_optional(&mut *tx)
        .await?;

        let Some((slot_number, was_activated)) = row else {
            tx.rollback().await?;
            return Ok(None);
        };
        let Some((status, phase)) = campaign else {
            tx.rollback().await?;
            return Ok(None);
        };
        if !may_exchange(&status, &phase, was_activated) {
            tx.rollback().await?;
            return Ok(None);
        }

        sqlx::query(
            "UPDATE invitations SET activated_at = COALESCE(activated_at, $3), \
             entry_count = entry_count + 1, \
             last_entry_at = GREATEST(last_entry_at, $3) \
             WHERE campaign_id = $1 AND slot_number = $2",
        )
        .bind(&campaign_id)
        .bind(slot_number)
        .bind(session.created_at)
        .execute(&mut *tx)
        .await
        .context("recording first invitation activation")?;

        // `session.created_at` is taken before this transaction waits for the invitation
        // lock, so a concurrent exchange can revoke a session stamped later than its own.
        // GREATEST keeps `revoked_at >= created_at` (auth_sessions_time_order_check).
        let revoked_session_ids: Vec<String> = sqlx::query_scalar(
            "UPDATE auth_sessions SET revoked_at = GREATEST($3, created_at) \
             WHERE campaign_id = $1 AND participant_number = $2 AND role = 'participant' \
               AND revoked_at IS NULL RETURNING id",
        )
        .bind(&campaign_id)
        .bind(slot_number)
        .bind(session.created_at)
        .fetch_all(&mut *tx)
        .await
        .context("rotating participant sessions during invitation exchange")?;

        sqlx::query(
            "INSERT INTO auth_sessions \
             (id, role, campaign_id, participant_number, csrf_hash, created_at, expires_at) \
             VALUES ($1, 'participant', $2, $3, $4, $5, $6)",
        )
        .bind(&session.id)
        .bind(&campaign_id)
        .bind(slot_number)
        .bind(&session.csrf_hash)
        .bind(session.created_at)
        .bind(session.expires_at)
        .execute(&mut *tx)
        .await
        .context("inserting participant session during invitation exchange")?;

        for revoked_session_id in revoked_session_ids {
            super::outbox::enqueue_outbox_event(
                &mut tx,
                &campaign_id,
                "session_revoked",
                super::outbox::session_revoked_payload(&revoked_session_id),
            )
            .await
            .context("enqueueing participant session revocation")?;
        }

        tx.commit().await?;
        Ok(Some(slot_number))
    }
}

#[cfg(test)]
mod tests {
    use super::{may_exchange, AdvanceCampaignPhaseOutcome, NewParticipantSession, PgStore};
    use crate::postgres::PgPoolConfig;
    use chrono::{Duration, Utc};
    use congratis_domain::PhaseAdvanceError;
    use std::time::{SystemTime, UNIX_EPOCH};

    async fn test_pool() -> sqlx::PgPool {
        PgPoolConfig::from_env()
            .expect("DATABASE_URL must be configured")
            .connect_and_verify()
            .await
            .expect("PostgreSQL 18 schema must be migrated")
    }

    async fn phase_fixture(pool: &sqlx::PgPool, submitted: i16) -> (String, u128) {
        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock")
            .as_nanos();
        let campaign_id = format!("phase-advance-{}-{suffix}", std::process::id());
        sqlx::query("INSERT INTO campaigns (id, name) VALUES ($1, $2)")
            .bind(&campaign_id)
            .bind("Phase advance integration test")
            .execute(pool)
            .await
            .expect("create phase test campaign");

        for slot in 1_i16..=4 {
            sqlx::query(
                "INSERT INTO invitations (campaign_id, slot_number, token_hash, activated_at) \
                 VALUES ($1, $2, $3, now())",
            )
            .bind(&campaign_id)
            .bind(slot)
            .bind(format!("{:064x}", suffix + slot as u128))
            .execute(pool)
            .await
            .expect("create phase test invitation");

            let session_id = format!("{:064x}", suffix + 10_000 + slot as u128);
            let csrf_hash = format!("{:064x}", suffix + 20_000 + slot as u128);
            sqlx::query(
                "INSERT INTO auth_sessions \
                 (id, role, campaign_id, participant_number, csrf_hash, created_at, expires_at) \
                 VALUES ($1, 'participant', $2, $3, $4, now(), now() + interval '30 days')",
            )
            .bind(session_id)
            .bind(&campaign_id)
            .bind(slot)
            .bind(csrf_hash)
            .execute(pool)
            .await
            .expect("create phase test participant session");

            if slot <= submitted {
                sqlx::query(
                    "INSERT INTO greetings (campaign_id, slot_number, surname, first_name, message) \
                     VALUES ($1, $2, 'Test', 'Participant', 'A test greeting')",
                )
                .bind(&campaign_id)
                .bind(slot)
                .execute(pool)
                .await
                .expect("create submitted phase test greeting");
            }
        }

        (campaign_id, suffix)
    }

    async fn cleanup_phase_fixture(pool: &sqlx::PgPool, campaign_id: &str) {
        sqlx::query("DELETE FROM event_outbox WHERE campaign_id = $1")
            .bind(campaign_id)
            .execute(pool)
            .await
            .expect("remove phase test outbox events");
        sqlx::query("DELETE FROM campaigns WHERE id = $1")
            .bind(campaign_id)
            .execute(pool)
            .await
            .expect("remove phase test campaign");
    }

    #[tokio::test]
    #[ignore = "requires a migrated PostgreSQL 18 database (run in the postgres CI job)"]
    async fn reissuing_a_permanent_invitation_increments_epoch_and_revokes_sessions() {
        let pool = test_pool().await;
        let (campaign_id, suffix) = phase_fixture(&pool, 1).await;
        let store = PgStore::new(pool.clone());
        let old_hash: String = sqlx::query_scalar(
            "SELECT token_hash FROM invitations WHERE campaign_id = $1 AND slot_number = 1",
        )
        .bind(&campaign_id)
        .fetch_one(&pool)
        .await
        .expect("read original invitation hash");

        let epoch = store
            .reissue_invitation_with_epoch(&campaign_id, 1, |next| {
                format!("{:064x}", suffix + next as u128 + 100_000)
            })
            .await
            .expect("reissue invitation")
            .expect("active invitation is eligible");
        assert_eq!(epoch, 1);

        let (stored_epoch, new_hash): (i32, String) = sqlx::query_as(
            "SELECT token_epoch, token_hash FROM invitations WHERE campaign_id = $1 AND slot_number = 1",
        )
        .bind(&campaign_id)
        .fetch_one(&pool)
        .await
        .expect("read reissued invitation");
        assert_eq!(stored_epoch, 1);
        assert_ne!(new_hash, old_hash);

        let revoked_sessions: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM auth_sessions WHERE campaign_id = $1 AND participant_number = 1 AND revoked_at IS NOT NULL",
        )
        .bind(&campaign_id)
        .fetch_one(&pool)
        .await
        .expect("count sessions revoked by reissue");
        assert_eq!(revoked_sessions, 1);

        cleanup_phase_fixture(&pool, &campaign_id).await;
    }

    #[tokio::test]
    #[ignore = "requires a migrated PostgreSQL 18 database (run in the postgres CI job)"]
    async fn invitation_epoch_overflow_is_rejected_without_changing_the_token() {
        let pool = test_pool().await;
        let (campaign_id, _) = phase_fixture(&pool, 0).await;
        let store = PgStore::new(pool.clone());
        sqlx::query(
            "UPDATE invitations SET token_epoch = $3 WHERE campaign_id = $1 AND slot_number = $2",
        )
        .bind(&campaign_id)
        .bind(1_i16)
        .bind(i32::MAX)
        .execute(&pool)
        .await
        .expect("set invitation epoch to maximum");

        let old_hash: String = sqlx::query_scalar(
            "SELECT token_hash FROM invitations WHERE campaign_id = $1 AND slot_number = 1",
        )
        .bind(&campaign_id)
        .fetch_one(&pool)
        .await
        .expect("read invitation hash before overflow attempt");

        let result = store
            .reissue_invitation_with_epoch(&campaign_id, 1, |epoch| {
                format!("unexpected-epoch-{epoch}")
            })
            .await;
        assert!(result.is_err(), "epoch overflow must fail closed");

        let (epoch, hash): (i32, String) = sqlx::query_as(
            "SELECT token_epoch, token_hash FROM invitations WHERE campaign_id = $1 AND slot_number = 1",
        )
        .bind(&campaign_id)
        .fetch_one(&pool)
        .await
        .expect("read invitation after overflow attempt");
        assert_eq!(epoch, i32::MAX);
        assert_eq!(hash, old_hash);

        cleanup_phase_fixture(&pool, &campaign_id).await;
    }

    #[tokio::test]
    #[ignore = "requires a migrated PostgreSQL 18 database (run in the postgres CI job)"]
    async fn every_successful_reusable_invitation_exchange_increments_entry_count() {
        let pool = test_pool().await;
        let (campaign_id, suffix) = phase_fixture(&pool, 0).await;
        let store = PgStore::new(pool.clone());
        let token_hash = format!("{:064x}", suffix + 1);

        for index in 0..2_u128 {
            let created_at = Utc::now() + Duration::seconds(index as i64);
            let session = NewParticipantSession {
                id: format!("{:064x}", suffix + 30_000 + index),
                csrf_hash: format!("{:064x}", suffix + 40_000 + index),
                created_at,
                expires_at: created_at + Duration::days(30),
            };
            assert_eq!(
                store
                    .exchange_invitation(&token_hash, &session)
                    .await
                    .expect("exchange invitation"),
                Some(1)
            );
        }

        let (entry_count, last_entry_at): (i32, chrono::DateTime<Utc>) = sqlx::query_as(
            "SELECT entry_count, last_entry_at FROM invitations WHERE campaign_id = $1 AND slot_number = 1",
        )
        .bind(&campaign_id)
        .fetch_one(&pool)
        .await
        .expect("read invitation entry statistics");
        assert_eq!(entry_count, 2);
        assert!(last_entry_at > Utc::now() - Duration::minutes(1));

        let initial_session_id = format!("{:064x}", suffix + 10_001);
        let first_exchange_session_id = format!("{:064x}", suffix + 30_000);
        let second_exchange_session_id = format!("{:064x}", suffix + 30_001);
        let active_session_ids: Vec<String> = sqlx::query_scalar(
            "SELECT id FROM auth_sessions \
             WHERE campaign_id = $1 AND participant_number = 1 \
               AND role = 'participant' AND revoked_at IS NULL",
        )
        .bind(&campaign_id)
        .fetch_all(&pool)
        .await
        .expect("read active participant sessions");
        assert_eq!(active_session_ids, vec![second_exchange_session_id.clone()]);
        assert!(!store
            .is_auth_session_active(&initial_session_id)
            .await
            .expect("check original session state"));
        assert!(store
            .is_auth_session_active(&second_exchange_session_id)
            .await
            .expect("check replacement session state"));

        let revocation_payloads: Vec<serde_json::Value> = sqlx::query_scalar(
            "SELECT payload FROM event_outbox \
             WHERE campaign_id = $1 AND event_type = 'session_revoked' ORDER BY id",
        )
        .bind(&campaign_id)
        .fetch_all(&pool)
        .await
        .expect("read session revocation outbox events");
        assert_eq!(revocation_payloads.len(), 2);
        assert_eq!(
            revocation_payloads[0]
                .get("target_session_id")
                .and_then(serde_json::Value::as_str),
            Some(initial_session_id.as_str())
        );
        assert_eq!(
            revocation_payloads[1]
                .get("target_session_id")
                .and_then(serde_json::Value::as_str),
            Some(first_exchange_session_id.as_str())
        );
        for payload in revocation_payloads {
            assert_eq!(
                payload.get("reason").and_then(serde_json::Value::as_str),
                Some("replaced")
            );
            assert!(payload.get("campaign_id").is_none());
            assert!(payload.get("csrf_token").is_none());
        }

        cleanup_phase_fixture(&pool, &campaign_id).await;
    }

    #[tokio::test]
    #[ignore = "requires a migrated PostgreSQL 18 database (run in the postgres CI job)"]
    async fn moderator_link_projection_includes_participant_details_and_likes_during_voting() {
        let pool = test_pool().await;
        let (campaign_id, _) = phase_fixture(&pool, 1).await;
        let store = PgStore::new(pool.clone());

        sqlx::query("UPDATE campaigns SET phase = 'voting' WHERE id = $1")
            .bind(&campaign_id)
            .execute(&pool)
            .await
            .expect("move campaign into voting");
        sqlx::query(
            "INSERT INTO greetings (campaign_id, slot_number, surname, first_name, message) \
             VALUES ($1, 2, 'Visible', 'Participant', 'Second greeting')",
        )
        .bind(&campaign_id)
        .execute(&pool)
        .await
        .expect("create target greeting");
        sqlx::query(
            "INSERT INTO greeting_likes (campaign_id, target_number, voter_number) VALUES ($1, 2, 1)",
        )
        .bind(&campaign_id)
        .execute(&pool)
        .await
        .expect("create participant like");

        let records = store
            .list_campaign_link_records(&campaign_id)
            .await
            .expect("read moderator link projection");
        assert_eq!(records.len(), 4);
        let voter = records
            .iter()
            .find(|record| record.slot_number == 1)
            .unwrap();
        assert_eq!(voter.surname.as_deref(), Some("Test"));
        assert_eq!(voter.first_name.as_deref(), Some("Participant"));
        assert_eq!(voter.likes_given, 1);
        assert!(voter.submitted);

        cleanup_phase_fixture(&pool, &campaign_id).await;
    }

    #[test]
    fn invitation_exchange_requires_active_campaign_and_allows_activated_participants_in_later_phases(
    ) {
        assert!(may_exchange("active", "writing", false));
        assert!(may_exchange("active", "writing", true));
        assert!(!may_exchange("active", "voting", false));
        assert!(!may_exchange("active", "presentation", false));
        assert!(may_exchange("active", "voting", true));
        assert!(may_exchange("active", "presentation", true));
        assert!(!may_exchange("archived", "writing", true));
        assert!(!may_exchange("deleted", "presentation", true));
    }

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

    #[tokio::test]
    #[ignore = "requires a migrated PostgreSQL 18 database (run in the postgres CI job)"]
    async fn writing_to_voting_deactivates_unused_slots_revokes_sessions_and_enqueues_outbox() {
        let pool = test_pool().await;
        let (campaign_id, _) = phase_fixture(&pool, 3).await;
        let store = PgStore::new(pool.clone());

        let outcome = store
            .advance_campaign_phase(&campaign_id, "writing")
            .await
            .expect("advance campaign phase");
        assert_eq!(
            outcome,
            AdvanceCampaignPhaseOutcome::Advanced {
                previous: "writing",
                phase: "voting",
            }
        );

        let phase: String = sqlx::query_scalar("SELECT phase FROM campaigns WHERE id = $1")
            .bind(&campaign_id)
            .fetch_one(&pool)
            .await
            .expect("read campaign phase");
        assert_eq!(phase, "voting");

        let deactivated: Option<chrono::DateTime<Utc>> = sqlx::query_scalar(
            "SELECT deactivated_at FROM invitations WHERE campaign_id = $1 AND slot_number = 4",
        )
        .bind(&campaign_id)
        .fetch_one(&pool)
        .await
        .expect("read unused invitation state");
        assert!(deactivated.is_some());

        let active_submitted_sessions: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM auth_sessions \
             WHERE campaign_id = $1 AND participant_number BETWEEN 1 AND 3 AND revoked_at IS NULL",
        )
        .bind(&campaign_id)
        .fetch_one(&pool)
        .await
        .expect("count submitted participant sessions");
        assert_eq!(active_submitted_sessions, 3);

        let revoked_unused_sessions: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM auth_sessions \
             WHERE campaign_id = $1 AND participant_number = 4 AND revoked_at IS NOT NULL",
        )
        .bind(&campaign_id)
        .fetch_one(&pool)
        .await
        .expect("count revoked unused participant sessions");
        assert_eq!(revoked_unused_sessions, 1);

        let event: (String, serde_json::Value, Option<chrono::DateTime<Utc>>) = sqlx::query_as(
            "SELECT event_type, payload, dispatched_at FROM event_outbox \
                 WHERE campaign_id = $1 AND event_type = 'phase_changed'",
        )
        .bind(&campaign_id)
        .fetch_one(&pool)
        .await
        .expect("read phase changed outbox event");
        assert_eq!(event.0, "phase_changed");
        assert_eq!(
            event.1,
            serde_json::json!({"campaign_id": campaign_id, "phase": "voting"})
        );
        assert!(event.2.is_none(), "dispatcher owns post-commit delivery");

        cleanup_phase_fixture(&pool, &campaign_id).await;
    }

    #[tokio::test]
    #[ignore = "requires a migrated PostgreSQL 18 database (run in the postgres CI job)"]
    async fn insufficient_greetings_leave_campaign_and_outbox_unchanged() {
        let pool = test_pool().await;
        let (campaign_id, _) = phase_fixture(&pool, 2).await;
        let store = PgStore::new(pool.clone());

        let outcome = store
            .advance_campaign_phase(&campaign_id, "writing")
            .await
            .expect("evaluate insufficient phase advance");
        assert_eq!(
            outcome,
            AdvanceCampaignPhaseOutcome::Rejected(PhaseAdvanceError::NotEnoughGreetings {
                required: 3,
                actual: 2,
            })
        );

        let phase: String = sqlx::query_scalar("SELECT phase FROM campaigns WHERE id = $1")
            .bind(&campaign_id)
            .fetch_one(&pool)
            .await
            .expect("read unchanged campaign phase");
        assert_eq!(phase, "writing");

        let deactivated: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM invitations WHERE campaign_id = $1 AND deactivated_at IS NOT NULL",
        )
        .bind(&campaign_id)
        .fetch_one(&pool)
        .await
        .expect("count deactivated invitations");
        assert_eq!(deactivated, 0);

        let events: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM event_outbox WHERE campaign_id = $1 AND event_type = 'phase_changed'",
        )
        .bind(&campaign_id)
        .fetch_one(&pool)
        .await
        .expect("count phase events");
        assert_eq!(events, 0);

        cleanup_phase_fixture(&pool, &campaign_id).await;
    }

    #[tokio::test]
    #[ignore = "requires a migrated PostgreSQL 18 database (run in the postgres CI job)"]
    async fn concurrent_phase_advance_commits_only_one_transition_and_event() {
        let pool = test_pool().await;
        let (campaign_id, _) = phase_fixture(&pool, 3).await;
        let store = PgStore::new(pool.clone());

        let (first, second) = tokio::join!(
            store.advance_campaign_phase(&campaign_id, "writing"),
            store.advance_campaign_phase(&campaign_id, "writing"),
        );
        let outcomes = [
            first.expect("first concurrent phase advance"),
            second.expect("second concurrent phase advance"),
        ];
        assert_eq!(
            outcomes
                .iter()
                .filter(|outcome| matches!(outcome, AdvanceCampaignPhaseOutcome::Advanced { .. }))
                .count(),
            1
        );
        assert_eq!(
            outcomes
                .iter()
                .filter(|outcome| matches!(
                    outcome,
                    AdvanceCampaignPhaseOutcome::Rejected(PhaseAdvanceError::PhaseMismatch)
                ))
                .count(),
            1
        );

        let events: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM event_outbox WHERE campaign_id = $1 AND event_type = 'phase_changed'",
        )
        .bind(&campaign_id)
        .fetch_one(&pool)
        .await
        .expect("count concurrent phase events");
        assert_eq!(events, 1);

        cleanup_phase_fixture(&pool, &campaign_id).await;
    }

    #[tokio::test]
    #[ignore = "requires a migrated PostgreSQL 18 database (run in the postgres CI job)"]
    async fn invitation_last_entry_at_never_moves_backwards() {
        let pool = test_pool().await;
        let (campaign_id, suffix) = phase_fixture(&pool, 0).await;
        let store = PgStore::new(pool.clone());
        let token_hash = format!("{:064x}", suffix + 1);
        let earlier = Utc::now();
        let later = earlier + Duration::seconds(10);

        // Exchanges can commit in a different order than the timestamps the
        // app stamped on them before waiting for the invitation lock.
        for (index, created_at) in [later, earlier].into_iter().enumerate() {
            let session = NewParticipantSession {
                id: format!("{:064x}", suffix + 70_000 + index as u128),
                csrf_hash: format!("{:064x}", suffix + 80_000 + index as u128),
                created_at,
                expires_at: created_at + Duration::days(30),
            };
            assert_eq!(
                store
                    .exchange_invitation(&token_hash, &session)
                    .await
                    .expect("exchange invitation"),
                Some(1)
            );
        }

        let (entry_count, last_entry_at): (i32, chrono::DateTime<Utc>) = sqlx::query_as(
            "SELECT entry_count, last_entry_at FROM invitations WHERE campaign_id = $1 AND slot_number = 1",
        )
        .bind(&campaign_id)
        .fetch_one(&pool)
        .await
        .expect("read invitation entry statistics");
        assert_eq!(entry_count, 2);
        assert!(
            last_entry_at > earlier + Duration::seconds(5),
            "an exchange stamped earlier must not move last_entry_at backwards"
        );

        cleanup_phase_fixture(&pool, &campaign_id).await;
    }

    #[tokio::test]
    #[ignore = "requires a migrated PostgreSQL 18 database (run in the postgres CI job)"]
    async fn concurrent_reusable_invitation_exchanges_revoke_every_superseded_session() {
        let pool = test_pool().await;
        let (campaign_id, suffix) = phase_fixture(&pool, 0).await;
        let store = PgStore::new(pool.clone());
        let token_hash = format!("{:064x}", suffix + 1);
        let created_at = Utc::now();
        let first = NewParticipantSession {
            id: format!("{:064x}", suffix + 50_001),
            csrf_hash: format!("{:064x}", suffix + 60_001),
            created_at,
            expires_at: created_at + Duration::days(30),
        };
        let second = NewParticipantSession {
            id: format!("{:064x}", suffix + 50_002),
            csrf_hash: format!("{:064x}", suffix + 60_002),
            created_at: created_at + Duration::milliseconds(1),
            expires_at: created_at + Duration::days(30),
        };

        let (first_result, second_result) = tokio::join!(
            store.exchange_invitation(&token_hash, &first),
            store.exchange_invitation(&token_hash, &second),
        );
        assert_eq!(first_result.expect("first concurrent exchange"), Some(1));
        assert_eq!(second_result.expect("second concurrent exchange"), Some(1));

        let active_ids: Vec<String> = sqlx::query_scalar(
            "SELECT id FROM auth_sessions \
             WHERE campaign_id = $1 AND participant_number = 1 \
               AND role = 'participant' AND revoked_at IS NULL",
        )
        .bind(&campaign_id)
        .fetch_all(&pool)
        .await
        .expect("read active sessions after concurrent exchanges");
        assert_eq!(active_ids.len(), 1);
        assert!(
            active_ids[0] == first.id || active_ids[0] == second.id,
            "exactly one concurrent exchange must own the active session"
        );

        let revoked_ids: Vec<String> = sqlx::query_scalar(
            "SELECT id FROM auth_sessions \
             WHERE campaign_id = $1 AND participant_number = 1 \
               AND role = 'participant' AND revoked_at IS NOT NULL ORDER BY id",
        )
        .bind(&campaign_id)
        .fetch_all(&pool)
        .await
        .expect("read superseded participant sessions");
        assert_eq!(revoked_ids.len(), 2);

        let event_targets: Vec<String> = sqlx::query_scalar(
            "SELECT payload->>'target_session_id' FROM event_outbox \
             WHERE campaign_id = $1 AND event_type = 'session_revoked' ORDER BY id",
        )
        .bind(&campaign_id)
        .fetch_all(&pool)
        .await
        .expect("read concurrent revocation events");
        assert_eq!(event_targets.len(), 2);
        for revoked_id in revoked_ids {
            assert!(event_targets.contains(&revoked_id));
        }

        cleanup_phase_fixture(&pool, &campaign_id).await;
    }
}
