use anyhow::{bail, Result};
use futures::TryStreamExt;
use reql::{r, Session};
use serde_json::Value;
use std::time::Duration;
use tokio::sync::{broadcast, watch};

use super::{GreetingEvent, Ornament, Store, LEGACY_CAMPAIGN_ID, TABLE};

impl Store {
    pub async fn supervise_changefeed(self, sender: broadcast::Sender<GreetingEvent>) {
        let mut backoff_seconds = 1u64;
        loop {
            let outcome = match self.connection.connect().await {
                Ok(session) => self.consume_changefeed(&session, &sender, None).await,
                Err(error) => Err(error),
            };

            match outcome {
                Ok(()) => tracing::warn!("RethinkDB Changefeed ended; reconnecting"),
                Err(error) => tracing::error!(?error, "RethinkDB Changefeed failed; reconnecting"),
            }

            tokio::time::sleep(Duration::from_secs(backoff_seconds)).await;
            backoff_seconds = (backoff_seconds * 2).min(30);
        }
    }

    pub async fn subscribe_changefeed(
        &self,
        sender: &broadcast::Sender<GreetingEvent>,
        ready: watch::Sender<bool>,
    ) -> Result<()> {
        let session = self.connection.connect().await?;
        self.consume_changefeed(&session, sender, Some(&ready))
            .await
    }

    async fn consume_changefeed(
        &self,
        session: &Session,
        sender: &broadcast::Sender<GreetingEvent>,
        ready: Option<&watch::Sender<bool>>,
    ) -> Result<()> {
        let mut options = reql::cmd::changes::Options::default();
        options.include_initial = Some(true);
        options.include_states = Some(true);
        options.include_types = Some(true);

        // This session is dedicated to the long-lived feed. The reql driver
        // locks a Session while a Changefeed is active, so CRUD uses self.session.
        let mut stream = r
            .db(self.database.as_str())
            .table(TABLE)
            // The shared feed serves participants and admins across campaigns,
            // so keep campaign scoping at the authenticated SSE subscriber. The
            // database only streams submitted greetings, not unused invitations.
            .filter(reql::func!(|ornament| ornament.get_field("used").eq(true)))
            .changes(options)
            .run::<_, Value>(session);

        while let Some(change) = stream.try_next().await? {
            if change.get("state").and_then(Value::as_str) == Some("ready") {
                if let Some(ready) = ready {
                    let _ = ready.send(true);
                }
                continue;
            }

            if let Some(message) = change.get("error").and_then(Value::as_str) {
                bail!("RethinkDB Changefeed overflow/error: {message}");
            }

            let Some(new_value) = change.get("new_val") else {
                // State notifications and uninitial notifications are not greetings.
                continue;
            };
            if new_value.is_null() {
                continue;
            }

            let ornament: Ornament = serde_json::from_value(new_value.clone())?;
            if !ornament.used {
                continue;
            }

            let (Some(display_name), Some(message)) = (ornament.display_name, ornament.message)
            else {
                continue;
            };

            let campaign_id = ornament
                .campaign_id
                .clone()
                .unwrap_or_else(|| LEGACY_CAMPAIGN_ID.to_owned());
            let _ = sender.send(GreetingEvent {
                campaign_id,
                ornament_number: ornament.ornament_number,
                display_name,
                surname: ornament.surname,
                first_name: ornament.first_name,
                avatar_filename: ornament.avatar_filename,
                message,
            });
        }

        Ok(())
    }
}
