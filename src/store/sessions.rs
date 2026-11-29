use super::*;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AuthSession {
    pub id: String,
    pub subject_id: String,
    pub role: String,
    pub csrf_hash: String,
    pub created_at: i64,
    pub expires_at: i64,
    #[serde(default)]
    pub revoked: bool,
    #[serde(default)]
    pub campaign_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ParticipantSummary {
    pub ornament_number: i16,
    pub activated: bool,
    pub submitted: bool,
    pub revoked: bool,
    pub display_name: Option<String>,
    #[serde(default)]
    pub surname: Option<String>,
    #[serde(default)]
    pub first_name: Option<String>,
    #[serde(default)]
    pub avatar_filename: Option<String>,
    pub created_at: i64,
    pub used_at: Option<i64>,
    #[serde(default)]
    pub like_count: usize,
}
impl Store {
    pub async fn create_auth_session(&self, session: &AuthSession) -> Result<()> {
        let result = self
            .first::<WriteResult>(
                r.db(self.database.as_str())
                    .table(SESSIONS_TABLE)
                    .insert(session),
            )
            .await?
            .ok_or_else(|| anyhow!("missing session insert result"))?;
        if result.errors != 0 || result.inserted != 1 {
            bail!(
                "session insert failed: {}",
                result.first_error.unwrap_or_default()
            );
        }
        Ok(())
    }
    pub async fn get_auth_session(&self, id: &str) -> Result<Option<AuthSession>> {
        let value: Option<Value> = self
            .first(r.db(self.database.as_str()).table(SESSIONS_TABLE).get(id))
            .await?;
        match value {
            None | Some(Value::Null) => Ok(None),
            Some(value) => Ok(Some(serde_json::from_value(value)?)),
        }
    }
    pub async fn revoke_auth_session(&self, id: &str) -> Result<()> {
        let _: Option<Value> = self
            .first(
                r.db(self.database.as_str())
                    .table(SESSIONS_TABLE)
                    .get(id)
                    .update(json!({"revoked": true})),
            )
            .await?;
        Ok(())
    }

    /// Removes sessions that can no longer authenticate any request.
    /// Revoked sessions are safe to remove immediately; expired sessions are
    /// removed once their expiry timestamp has passed.
    pub async fn prune_auth_sessions(&self, now: i64) -> Result<u64> {
        let expired_or_revoked = reql::func!(|session| {
            session
                .clone()
                .get_field("revoked")
                .default(r.expr(false))
                .eq(true)
                .or(session.get_field("expires_at").le(r.expr(now)))
        });
        let result = self
            .first::<WriteResult>(
                r.db(self.database.as_str())
                    .table(SESSIONS_TABLE)
                    .filter(expired_or_revoked)
                    .delete(()),
            )
            .await?
            .ok_or_else(|| anyhow!("missing expired session cleanup result"))?;
        if result.errors != 0 {
            bail!(
                "expired session cleanup failed: {}",
                result.first_error.unwrap_or_default()
            );
        }
        Ok(result.deleted)
    }
    pub async fn list_participants(&self) -> Result<Vec<ParticipantSummary>> {
        self.list_campaign_participants(LEGACY_CAMPAIGN_ID).await
    }
}

impl Store {}
