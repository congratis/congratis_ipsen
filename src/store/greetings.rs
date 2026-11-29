use super::*;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub(super) struct GreetingLike {
    pub(super) id: String,
    pub(super) campaign_id: String,
    pub(super) target_number: i16,
    pub(super) voter_number: i16,
    pub(super) created_at: i64,
}

impl Store {
    pub async fn list_greetings(&self) -> Result<Vec<Ornament>> {
        self.list_campaign_greetings(LEGACY_CAMPAIGN_ID).await
    }

    pub(super) async fn list_campaign_like_rows(\n        &self,\n        campaign_id: &str,\n    ) -> Result<Vec<GreetingLike>> {
        let mut stream = r
            .db(self.database.as_str())
            .table(LIKES_TABLE)
            .filter(reql::func!(|document| document
                .get_field("campaign_id")
                .eq(campaign_id)))
            .run::<_, GreetingLike>(&self.session);
        let mut likes = Vec::new();
        while let Some(like) = stream.try_next().await? {
            likes.push(like);
        }
        Ok(likes)
    }

    pub async fn list_campaign_greetings(&self, campaign_id: &str) -> Result<Vec<Ornament>> {
        let mut ornaments = self.list_campaign_ornaments(campaign_id).await?;
        let likes = self.list_campaign_like_rows(campaign_id).await?;
        for ornament in &mut ornaments {
            ornament.liked_by = likes
                .iter()
                .filter(|like| like.target_number == ornament.ornament_number)
                .map(|like| like.voter_number)
                .collect();
        }
        Ok(ornaments
            .into_iter()
            .filter(|ornament| ornament.used)
            .collect())
    }


    /// Toggles a campaign-scoped like using a deterministic primary key.
    /// The likes table guarantees at most one record per voter and greeting.
    pub async fn toggle_greeting_like(
        &self,
        campaign_id: &str,
        voter_number: i16,
        target_number: i16,
    ) -> Result<Option<(bool, usize)>> {
        if voter_number == target_number {
            return Ok(None);
        }
        let ornament_id = if campaign_id == LEGACY_CAMPAIGN_ID {
            json!(target_number)
        } else {
            json!(campaign_ornament_key(campaign_id, target_number))
        };
        let target: Option<Ornament> = self
            .first_optional(r.db(self.database.as_str()).table(TABLE).get(ornament_id))
            .await?;
        let Some(target) = target else {
            return Ok(None);
        };
        if !target.used
            || target.campaign_id.as_deref().unwrap_or(LEGACY_CAMPAIGN_ID) != campaign_id
        {
            return Ok(None);
        }

        let like_id = format!("{campaign_id}:{target_number}:{voter_number}");
        let existing: Option<GreetingLike> = self
            .first_optional(
                r.db(self.database.as_str())
                    .table(LIKES_TABLE)
                    .get(like_id.clone()),
            )
            .await?;
        let liked = if existing.is_some() {
            let result = self
                .first::<WriteResult>(
                    r.db(self.database.as_str())
                        .table(LIKES_TABLE)
                        .get(like_id)
                        .delete(()),
                )
                .await?
                .ok_or_else(|| anyhow!("missing greeting unlike result"))?;
            if result.errors != 0 {
                bail!(
                    "greeting unlike failed: {}",
                    result.first_error.unwrap_or_default()
                );
            }
            false
        } else {
            let result = self
                .first::<WriteResult>(r.db(self.database.as_str()).table(LIKES_TABLE).insert(
                    json!({
                        "id": like_id,
                        "campaign_id": campaign_id,
                        "target_number": target_number,
                        "voter_number": voter_number,
                        "created_at": Utc::now().timestamp()
                    }),
                ))
                .await?
                .ok_or_else(|| anyhow!("missing greeting like result"))?;
            if result.errors != 0 {
                // Another request may have inserted the same deterministic key
                // after our read. Treat that as already liked, not as a 500.
                let raced: Option<GreetingLike> = self
                    .first_optional(
                        r.db(self.database.as_str())
                            .table(LIKES_TABLE)
                            .get(format!("{campaign_id}:{target_number}:{voter_number}")),
                    )
                    .await?;
                if raced.is_none() {
                    bail!(
                        "greeting like failed: {}",
                        result.first_error.unwrap_or_default()
                    );
                }
            }
            true
        };
        let like_count = self
            .list_campaign_like_rows(campaign_id)
            .await?
            .iter()
            .filter(|like| like.target_number == target_number)
            .count();
        Ok(Some((liked, like_count)))
    }


    pub async fn claim_greeting(
        &self,
        campaign_id: &str,
        number: i16,
        surname: &str,
        first_name: &str,
        avatar_filename: Option<&str>,
        message: &str,
    ) -> Result<bool> {
        if self
            .get_campaign(campaign_id)
            .await?
            .is_none_or(|campaign| campaign.status != "active")
        {
            return Ok(false);
        }
        let update = reql::func!(|document| {
            r.branch(
                r.args((
                    document
                        .clone()
                        .get_field("activated")
                        .default(r.expr(false))
                        .and(
                            document
                                .clone()
                                .get_field("revoked")
                                .default(r.expr(false))
                                .eq(false),
                        )
                        .and(document.clone().get_field("used").eq(false)),
                    document.clone().merge(r.expr(json!({
                        "used": true,
                        "surname": surname,
                        "first_name": first_name,
                        "display_name": format!("{} {}", surname, first_name),
                        "avatar_filename": avatar_filename,
                        "message": message,
                        "used_at": Utc::now().timestamp()
                    }))),
                    document,
                )),
            )
        });
        let id = if campaign_id == LEGACY_CAMPAIGN_ID {
            json!(number)
        } else {
            json!(campaign_ornament_key(campaign_id, number))
        };
        let result = self
            .first::<WriteResult>(
                r.db(self.database.as_str())
                    .table(TABLE)
                    .get(id)
                    .update(update),
            )
            .await?
            .ok_or_else(|| anyhow!("missing greeting claim result"))?;
        if result.errors != 0 {
            bail!(
                "greeting claim failed: {}",
                result.first_error.unwrap_or_default()
            );
        }
        Ok(result.replaced == 1)
    }
}
