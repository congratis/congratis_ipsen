use super::*;

impl Store {
    pub async fn insert_invitations(&self, invitations: &[(i16, String)]) -> Result<()> {
        // The legacy campaign is a stable system scope even on a fresh database
        // where no pre-existing ornaments were present during startup migration.
        if self.get_campaign(LEGACY_CAMPAIGN_ID).await?.is_none() {
            self.create_campaign(LEGACY_CAMPAIGN_ID, "Существующая кампания")
                .await?;
        }
        let existing = self.list_ornaments().await?;
        if !existing.is_empty() {
            bail!("ornaments table is not empty; refusing to overwrite invitations");
        }

        let mut numbers = std::collections::HashSet::new();
        let mut hashes = std::collections::HashSet::new();
        for (number, token_hash) in invitations {
            if !(1..=35).contains(number) || !numbers.insert(*number) {
                bail!("invitation ornament numbers must be unique values between 1 and 35");
            }
            if !hashes.insert(token_hash) {
                bail!("duplicate invitation token hash in batch");
            }
        }

        let created_at = Utc::now().timestamp();
        let documents: Vec<Value> = invitations
            .iter()
            .map(|(number, token_hash)| {
                json!({
                    "id": number,
                    "ornament_number": number,
                    "campaign_id": LEGACY_CAMPAIGN_ID,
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
            .ok_or_else(|| anyhow!("RethinkDB returned no insert result"))?;

        if result.errors != 0 || result.inserted != invitations.len() as u64 {
            bail!(
                "invitation insert incomplete: inserted={}, errors={}, first_error={:?}",
                result.inserted,
                result.errors,
                result.first_error
            );
        }
        Ok(())
    }

    pub async fn claim_invitation(
        &self,
        token_hash: &str,
        display_name: &str,
        message: &str,
    ) -> Result<Option<i16>> {
        // get_all(token_hash, index).limit(1) selects at most one document.
        // The conditional update function and its state change execute in one
        // atomic single-document write; no read-then-write race is possible.
        let update = reql::func!(|document| {
            r.branch(r.args((
                document.clone().get_field("used").eq(false),
                document.clone().merge(r.expr(json!({
                    "used": true,
                    "display_name": display_name,
                    "message": message,
                    "used_at": Utc::now().timestamp()
                }))),
                document,
            )))
        });

        let query = r
            .db(self.database.as_str())
            .table(TABLE)
            .get_all(r.args((token_hash, token_index_options())))
            .limit(1)
            .update(update);

        let result = self
            .first::<WriteResult>(query)
            .await?
            .ok_or_else(|| anyhow!("RethinkDB returned no invitation claim result"))?;

        if result.errors != 0 {
            bail!(
                "RethinkDB invitation claim failed: {}",
                result
                    .first_error
                    .unwrap_or_else(|| "unknown write error".into())
            );
        }

        if result.replaced != 1 {
            return Ok(None);
        }

        // The claimed document is read back by its indexed token. This read is
        // only for the response ornament number; it is not part of the claim.
        let mut stream = r
            .db(self.database.as_str())
            .table(TABLE)
            .get_all(r.args((token_hash, token_index_options())))
            .limit(1)
            .run::<_, Ornament>(&self.session);
        let claimed = stream
            .try_next()
            .await?
            .ok_or_else(|| anyhow!("claimed invitation disappeared after update"))?;
        Ok(Some(claimed.ornament_number))
    }

    pub async fn reissue_invitation(&self, ornament_number: i16, token_hash: &str) -> Result<bool> {
        let update = reql::func!(|document| {
            r.branch(
                r.args((
                    document
                        .clone()
                        .get_field("activated")
                        .default(r.expr(false))
                        .eq(false)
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
                    .get(ornament_number)
                    .update(update),
            )
            .await?
            .ok_or_else(|| anyhow!("missing invitation reissue result"))?;
        if result.errors != 0 {
            bail!(
                "invitation reissue failed: {}",
                result.first_error.unwrap_or_default()
            );
        }
        Ok(result.replaced == 1)
    }

    pub async fn revoke_invitation(&self, ornament_number: i16) -> Result<bool> {
        let update = reql::func!(|document| {
            r.branch(
                r.args((
                    document
                        .clone()
                        .get_field("activated")
                        .default(r.expr(false))
                        .eq(false)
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
                    .get(ornament_number)
                    .update(update),
            )
            .await?
            .ok_or_else(|| anyhow!("missing invitation revoke result"))?;
        if result.errors != 0 {
            bail!(
                "invitation revoke failed: {}",
                result.first_error.unwrap_or_default()
            );
        }
        Ok(result.replaced == 1)
    }

    pub async fn activate_invitation(&self, token_hash: &str) -> Result<Option<(i16, String)>> {
        let mut existing = r
            .db(self.database.as_str())
            .table(TABLE)
            .get_all(r.args((token_hash, token_index_options())))
            .limit(1)
            .run::<_, Ornament>(&self.session);
        let Some(invitation) = existing.try_next().await? else {
            return Ok(None);
        };
        drop(existing);
        let campaign_id = invitation
            .campaign_id
            .as_deref()
            .unwrap_or(LEGACY_CAMPAIGN_ID);
        if self
            .get_campaign(campaign_id)
            .await?
            .is_none_or(|campaign| campaign.status != "active")
        {
            return Ok(None);
        }

        let update = reql::func!(|document| {
            r.branch(
                r.args((
                    document
                        .clone()
                        .get_field("activated")
                        .default(r.expr(false))
                        .eq(false)
                        .and(
                            document
                                .clone()
                                .get_field("revoked")
                                .default(r.expr(false))
                                .eq(false),
                        )
                        .and(document.clone().get_field("used").eq(false)),
                    document.clone().merge(r.expr(json!({
                        "activated": true, "activated_at": Utc::now().timestamp()
                    }))),
                    document,
                )),
            )
        });
        let query = r
            .db(self.database.as_str())
            .table(TABLE)
            .get_all(r.args((token_hash, token_index_options())))
            .limit(1)
            .update(update);
        let result = self
            .first::<WriteResult>(query)
            .await?
            .ok_or_else(|| anyhow!("missing invitation activation result"))?;
        if result.errors != 0 {
            bail!(
                "invitation activation failed: {}",
                result.first_error.unwrap_or_default()
            );
        }
        if result.replaced != 1 {
            return Ok(None);
        }
        let mut stream = r
            .db(self.database.as_str())
            .table(TABLE)
            .get_all(r.args((token_hash, token_index_options())))
            .limit(1)
            .run::<_, Ornament>(&self.session);
        let item = stream
            .try_next()
            .await?
            .ok_or_else(|| anyhow!("activated invitation disappeared"))?;
        let campaign_id = item
            .campaign_id
            .unwrap_or_else(|| LEGACY_CAMPAIGN_ID.to_owned());
        Ok(Some((item.ornament_number, campaign_id)))
    }

    pub async fn rollback_invitation_activation(&self, token_hash: &str) -> Result<()> {
        let _: Option<Value> = self
            .first(
                r.db(self.database.as_str())
                    .table(TABLE)
                    .get_all(r.args((token_hash, token_index_options())))
                    .limit(1)
                    .update(json!({"activated": false})),
            )
            .await?;
        Ok(())
    }
}
