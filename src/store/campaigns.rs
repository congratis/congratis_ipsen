use super::*;

impl Store {
    pub async fn list_campaigns(&self) -> Result<Vec<Campaign>> {
        let mut stream = r
            .db(self.database.as_str())
            .table(CAMPAIGNS_TABLE)
            .run::<_, Campaign>(&self.session);
        let mut campaigns = Vec::new();
        while let Some(campaign) = stream.try_next().await? {
            campaigns.push(campaign);
        }
        campaigns.sort_by(|a, b| {
            b.created_at
                .cmp(&a.created_at)
                .then_with(|| a.name.cmp(&b.name))
        });
        Ok(campaigns)
    }

    pub async fn get_campaign(&self, campaign_id: &str) -> Result<Option<Campaign>> {
        let value: Option<Value> = self
            .first(
                r.db(self.database.as_str())
                    .table(CAMPAIGNS_TABLE)
                    .get(campaign_id),
            )
            .await?;
        match value {
            None | Some(Value::Null) => Ok(None),
            Some(value) => Ok(Some(serde_json::from_value(value)?)),
        }
    }

    pub async fn create_campaign(&self, campaign_id: &str, name: &str) -> Result<Campaign> {
        let name = name.trim();
        if campaign_id.trim().is_empty() || name.is_empty() || name.chars().count() > 100 {
            bail!("campaign ID and a campaign name of 1–100 characters are required");
        }
        if self.get_campaign(campaign_id).await?.is_some() {
            bail!("campaign already exists");
        }
        let now = Utc::now().timestamp();
        let campaign = Campaign {
            id: campaign_id.to_owned(),
            name: name.to_owned(),
            status: active_campaign_status(),
            created_at: now,
            updated_at: now,
            deletion_avatar_filenames: None,
        };
        let result = self
            .first::<WriteResult>(
                r.db(self.database.as_str())
                    .table(CAMPAIGNS_TABLE)
                    .insert(&campaign),
            )
            .await?
            .ok_or_else(|| anyhow!("missing campaign insert result"))?;
        if result.errors != 0 || result.inserted != 1 {
            bail!(
                "campaign insert failed: {}",
                result.first_error.unwrap_or_default()
            );
        }
        Ok(campaign)
    }

    /// Deletes a non-legacy campaign. The campaign is marked as deleting first;
    /// all cleanup steps are scoped and safe to retry after a partial failure.
    pub async fn prepare_campaign_deletion(
        &self,
        campaign_id: &str,
        confirmation: &str,
    ) -> Result<Option<Vec<String>>> {
        let Some(campaign) = self.get_campaign(campaign_id).await? else {
            return Ok(None);
        };
        validate_campaign_deletion(campaign_id, &campaign.name, confirmation)?;

        let now = Utc::now().timestamp();
        if campaign.status != "deleting" {
            let marked = self
                .first::<WriteResult>(
                    r.db(self.database.as_str())
                        .table(CAMPAIGNS_TABLE)
                        .get(campaign_id)
                        .update(json!({"status": "deleting", "updated_at": now})),
                )
                .await?
                .ok_or_else(|| anyhow!("missing campaign deletion marker result"))?;
            if marked.errors != 0 {
                bail!(
                    "campaign deletion marker failed: {}",
                    marked.first_error.unwrap_or_default()
                );
            }
        }

        // Persist the avatar snapshot before deleting invitation rows. If a later
        // cleanup step fails, a retry can still remove files whose DB rows are gone.
        let avatar_filenames = match campaign.deletion_avatar_filenames {
            Some(filenames) => filenames,
            None => {
                let ornaments = self.list_campaign_ornaments(campaign_id).await?;
                let filenames = ornaments
                    .iter()
                    .filter_map(|ornament| ornament.avatar_filename.clone())
                    .collect::<Vec<_>>();
                let saved = self
                    .first::<WriteResult>(
                        r.db(self.database.as_str())
                            .table(CAMPAIGNS_TABLE)
                            .get(campaign_id)
                            .update(json!({"deletion_avatar_filenames": filenames})),
                    )
                    .await?
                    .ok_or_else(|| anyhow!("missing campaign avatar snapshot result"))?;
                if saved.errors != 0 {
                    bail!(
                        "campaign avatar snapshot failed: {}",
                        saved.first_error.unwrap_or_default()
                    );
                }
                filenames
            }
        };
        let ornaments = self.list_campaign_ornaments(campaign_id).await?;

        // Remove only invitation documents that still carry this campaign ID.
        for ornament in ornaments {
            let result = self
                .first::<WriteResult>(
                    r.db(self.database.as_str())
                        .table(TABLE)
                        .get(ornament.id)
                        .delete(()),
                )
                .await?
                .ok_or_else(|| anyhow!("missing campaign invitation deletion result"))?;
            if result.errors != 0 {
                bail!(
                    "campaign invitation deletion failed: {}",
                    result.first_error.unwrap_or_default()
                );
            }
        }

        // Remove likes after the greeting documents have been deleted.
        for like in self.list_campaign_like_rows(campaign_id).await? {
            let result = self
                .first::<WriteResult>(
                    r.db(self.database.as_str())
                        .table(LIKES_TABLE)
                        .get(like.id)
                        .delete(()),
                )
                .await?
                .ok_or_else(|| anyhow!("missing campaign like deletion result"))?;
            if result.errors != 0 {
                bail!(
                    "campaign like deletion failed: {}",
                    result.first_error.unwrap_or_default()
                );
            }
        }

        // Delete participant sessions only; administrator sessions have no campaign ID.
        for _ in 0..2 {
            let mut stream = r
                .db(self.database.as_str())
                .table(SESSIONS_TABLE)
                .run::<_, Value>(&self.session);
            let mut session_ids = Vec::new();
            while let Some(session) = stream.try_next().await? {
                if session.get("role").and_then(Value::as_str) == Some("participant")
                    && session.get("campaign_id").and_then(Value::as_str) == Some(campaign_id)
                {
                    if let Some(id) = session.get("id").and_then(Value::as_str) {
                        session_ids.push(id.to_owned());
                    }
                }
            }
            drop(stream);
            for id in session_ids {
                let result = self
                    .first::<WriteResult>(
                        r.db(self.database.as_str())
                            .table(SESSIONS_TABLE)
                            .get(id.as_str())
                            .delete(()),
                    )
                    .await?
                    .ok_or_else(|| anyhow!("missing participant session deletion result"))?;
                if result.errors != 0 {
                    bail!(
                        "participant session deletion failed: {}",
                        result.first_error.unwrap_or_default()
                    );
                }
            }
        }

        // Keep the deleting campaign record and its avatar snapshot until the
        // caller confirms filesystem cleanup. A retry can safely repeat this step.
        Ok(Some(avatar_filenames))
    }

    pub async fn finalize_campaign_deletion(&self, campaign_id: &str) -> Result<bool> {
        let Some(campaign) = self.get_campaign(campaign_id).await? else {
            return Ok(false);
        };
        if campaign.status != "deleting" {
            bail!("campaign must be marked deleting before finalization");
        }
        let result = self
            .first::<WriteResult>(
                r.db(self.database.as_str())
                    .table(CAMPAIGNS_TABLE)
                    .get(campaign_id)
                    .delete(()),
            )
            .await?
            .ok_or_else(|| anyhow!("missing campaign record deletion result"))?;
        if result.errors != 0 {
            bail!(
                "campaign record deletion failed: {}",
                result.first_error.unwrap_or_default()
            );
        }
        Ok(result.deleted == 1)
    }

    /// Backwards-compatible boolean API for callers that do not manage avatar files.
    pub async fn delete_campaign(&self, campaign_id: &str, confirmation: &str) -> Result<bool> {
        let Some(_) = self
            .prepare_campaign_deletion(campaign_id, confirmation)
            .await?
        else {
            return Ok(false);
        };
        self.finalize_campaign_deletion(campaign_id).await
    }

    pub async fn list_campaign_ornaments(&self, campaign_id: &str) -> Result<Vec<Ornament>> {
        let mut stream = r
            .db(self.database.as_str())
            .table(TABLE)
            .get_all(r.args((campaign_id, campaign_index_options())))
            .run::<_, Ornament>(&self.session);
        let mut ornaments = Vec::new();
        while let Some(ornament) = stream.try_next().await? {
            ornaments.push(ornament);
        }
        ornaments.sort_by_key(|item| item.ornament_number);
        Ok(ornaments)
    }

    /// Inserts invitations under deterministic campaign-scoped primary keys.
    /// A slot collision or a globally duplicated token hash is rejected.
    pub async fn insert_campaign_invitations(
        &self,
        campaign_id: &str,
        invitations: &[(i16, String)],
    ) -> Result<()> {
        if self
            .get_campaign(campaign_id)
            .await?
            .is_none_or(|campaign| campaign.status != "active")
        {
            bail!("campaign does not exist or is not active");
        }
        if invitations.is_empty() {
            bail!("at least one invitation is required");
        }

        let existing = self.list_campaign_ornaments(campaign_id).await?;
        let occupied: std::collections::HashSet<i16> =
            existing.iter().map(|item| item.ornament_number).collect();
        let all_ornaments = self.list_ornaments().await?;
        let existing_hashes: std::collections::HashSet<String> = all_ornaments
            .into_iter()
            .map(|item| item.token_hash)
            .collect();
        let mut numbers = std::collections::HashSet::new();
        let mut hashes = std::collections::HashSet::new();

        for (number, token_hash) in invitations {
            if !(1..=35).contains(number) || occupied.contains(number) || !numbers.insert(*number) {
                bail!("invitation slots must be unique unused values between 1 and 35");
            }
            if existing_hashes.contains(token_hash) || !hashes.insert(token_hash) {
                bail!("duplicate invitation token hash");
            }
        }

        let created_at = Utc::now().timestamp();
        let documents: Vec<Value> = invitations
            .iter()
            .map(|(number, token_hash)| {
                json!({
                    "id": campaign_ornament_key(campaign_id, *number),
                    "ornament_number": number,
                    "campaign_id": campaign_id,
                    "token_hash": token_hash,
                    "used": false,
                    "activated": false,
                    "revoked": false,
                    "display_name": null,
                    "message": null,
                    "created_at": created_at,
                    "used_at": null
                })
            })
            .collect();

        let result = self
            .first::<WriteResult>(r.db(self.database.as_str()).table(TABLE).insert(documents))
            .await?
            .ok_or_else(|| anyhow!("missing campaign invitation insert result"))?;
        if result.errors != 0 || result.inserted != invitations.len() as u64 {
            bail!(
                "campaign invitation insert incomplete: inserted={}, errors={}, first_error={:?}",
                result.inserted,
                result.errors,
                result.first_error
            );
        }
        Ok(())
    }

    pub async fn list_campaign_participants(
        &self,
        campaign_id: &str,
    ) -> Result<Vec<ParticipantSummary>> {
        let ornaments = self.list_campaign_ornaments(campaign_id).await?;
        let likes = self.list_campaign_like_rows(campaign_id).await?;
        Ok(ornaments
            .into_iter()
            .map(|item| ParticipantSummary {
                ornament_number: item.ornament_number,
                activated: item.activated,
                submitted: item.used,
                revoked: item.revoked,
                display_name: item.display_name,
                surname: item.surname,
                first_name: item.first_name,
                avatar_filename: item.avatar_filename,
                created_at: item.created_at,
                used_at: item.used_at,
                like_count: likes
                    .iter()
                    .filter(|like| like.target_number == item.ornament_number)
                    .count(),
            })
            .collect())
    }

    pub async fn reissue_campaign_invitation(
        &self,
        campaign_id: &str,
        ornament_number: i16,
        token_hash: &str,
    ) -> Result<bool> {
        let id = campaign_ornament_key(campaign_id, ornament_number);
        let update = reql::func!(|document| {
            r.branch(
                r.args((
                    document
                        .clone()
                        .get_field("campaign_id")
                        .eq(campaign_id)
                        .and(
                            document
                                .clone()
                                .get_field("activated")
                                .default(r.expr(false))
                                .eq(false),
                        )
                        .and(document.clone().get_field("used").eq(false)),
                    document.clone().merge(r.expr(json!({
                        "token_hash": token_hash,
                        "revoked": false,
                        "created_at": Utc::now().timestamp()
                    }))),
                    document,
                )),
            )
        });
        let result = self
            .first::<WriteResult>(
                r.db(self.database.as_str())
                    .table(TABLE)
                    .get(id)
                    .update(update),
            )
            .await?
            .ok_or_else(|| anyhow!("missing campaign invitation reissue result"))?;
        if result.errors != 0 {
            bail!(
                "campaign invitation reissue failed: {}",
                result.first_error.unwrap_or_default()
            );
        }
        Ok(result.replaced == 1)
    }

    pub async fn revoke_campaign_invitation(
        &self,
        campaign_id: &str,
        ornament_number: i16,
    ) -> Result<bool> {
        let id = campaign_ornament_key(campaign_id, ornament_number);
        let update = reql::func!(|document| {
            r.branch(
                r.args((
                    document
                        .clone()
                        .get_field("campaign_id")
                        .eq(campaign_id)
                        .and(
                            document
                                .clone()
                                .get_field("activated")
                                .default(r.expr(false))
                                .eq(false),
                        )
                        .and(document.clone().get_field("used").eq(false)),
                    document.clone().merge(r.expr(json!({"revoked": true}))),
                    document,
                )),
            )
        });
        let result = self
            .first::<WriteResult>(
                r.db(self.database.as_str())
                    .table(TABLE)
                    .get(id)
                    .update(update),
            )
            .await?
            .ok_or_else(|| anyhow!("missing campaign invitation revoke result"))?;
        if result.errors != 0 {
            bail!(
                "campaign invitation revoke failed: {}",
                result.first_error.unwrap_or_default()
            );
        }
        Ok(result.replaced == 1)
    }
}
