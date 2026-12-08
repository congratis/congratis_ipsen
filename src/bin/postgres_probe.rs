use anyhow::{bail, Context, Result};
use christmas_greetings::postgres::{
    outbox::{PgOutboxDispatcher, OUTBOX_CHANNEL},
    store::{NewAdminSession, NewParticipantSession, PgStore},
    PgPoolConfig,
};
use chrono::{Duration, Utc};
use sqlx::{postgres::PgListener, Postgres, Transaction};
use tokio::sync::broadcast;

async fn expect_sqlstate(
    tx: &mut Transaction<'_, Postgres>,
    savepoint: &str,
    statement: &'static str,
    expected_code: &str,
) -> Result<()> {
    sqlx::query("SAVEPOINT constraint_probe")
        .execute(&mut **tx)
        .await?;

    let result = sqlx::query(statement).execute(&mut **tx).await;
    match result {
        Ok(_) => bail!("{savepoint}: statement unexpectedly succeeded"),
        Err(error) => {
            let actual_code = error
                .as_database_error()
                .and_then(|database_error| database_error.code());
            if actual_code.as_deref() != Some(expected_code) {
                bail!(
                    "{savepoint}: expected SQLSTATE {expected_code}, got {actual_code:?}: {error}"
                );
            }
        }
    }

    sqlx::query("ROLLBACK TO SAVEPOINT constraint_probe")
        .execute(&mut **tx)
        .await?;
    Ok(())
}

async fn verify_transactional_constraints(pool: &sqlx::PgPool) -> Result<()> {
    let mut tx = pool.begin().await?;

    let cascade_index_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pg_indexes
         WHERE schemaname = 'public'
           AND indexname IN (
               'auth_sessions_campaign_participant_idx',
               'event_outbox_campaign_idx',
               'auth_sessions_revoked_idx'
           )",
    )
    .fetch_one(&mut *tx)
    .await?;
    if cascade_index_count != 3 {
        bail!("expected both campaign cascade support indexes, found {cascade_index_count}");
    }

    sqlx::query("INSERT INTO campaigns (id, name) VALUES ('pg1-schema-probe', 'PG1 schema probe')")
        .execute(&mut *tx)
        .await?;

    sqlx::query(
        "INSERT INTO invitations (campaign_id, slot_number, token_hash) VALUES
            ('pg1-schema-probe', 1, repeat('a', 64)),
            ('pg1-schema-probe', 2, repeat('b', 64))",
    )
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO greetings
            (campaign_id, slot_number, surname, first_name, message) VALUES
            ('pg1-schema-probe', 1, 'Иванов', 'Иван', 'first'),
            ('pg1-schema-probe', 2, 'Петров', 'Пётр', 'second')",
    )
    .execute(&mut *tx)
    .await?;

    expect_sqlstate(
        &mut tx,
        "invalid_campaign_name",
        "INSERT INTO campaigns (id, name) VALUES ('pg1-invalid-name', '   ')",
        "23514",
    )
    .await?;

    expect_sqlstate(
        &mut tx,
        "slot_out_of_range",
        "INSERT INTO invitations (campaign_id, slot_number, token_hash)\n         VALUES ('pg1-schema-probe', 36, repeat('e', 64))",
        "23514",
    )
    .await?;

    expect_sqlstate(
        &mut tx,
        "duplicate_token",
        "INSERT INTO invitations (campaign_id, slot_number, token_hash)
         VALUES ('pg1-schema-probe', 3, repeat('a', 64))",
        "23505",
    )
    .await?;

    expect_sqlstate(
        &mut tx,
        "empty_surname",
        "INSERT INTO greetings
            (campaign_id, slot_number, surname, first_name, message)
         VALUES ('pg1-schema-probe', 3, '   ', 'Иван', 'message')",
        "23514",
    )
    .await?;

    expect_sqlstate(
        &mut tx,
        "empty_first_name",
        "INSERT INTO greetings
            (campaign_id, slot_number, surname, first_name, message)
         VALUES ('pg1-schema-probe', 3, 'Иванов', '   ', 'message')",
        "23514",
    )
    .await?;

    expect_sqlstate(
        &mut tx,
        "empty_message",
        "INSERT INTO greetings
            (campaign_id, slot_number, surname, first_name, message)
         VALUES ('pg1-schema-probe', 3, 'Иванов', 'Иван', '   ')",
        "23514",
    )
    .await?;

    expect_sqlstate(
        &mut tx,
        "surname_too_long",
        "INSERT INTO greetings
            (campaign_id, slot_number, surname, first_name, message)
         VALUES ('pg1-schema-probe', 3, repeat('я', 81), 'Иван', 'message')",
        "23514",
    )
    .await?;

    expect_sqlstate(
        &mut tx,
        "message_too_long",
        "INSERT INTO greetings
            (campaign_id, slot_number, surname, first_name, message)
         VALUES ('pg1-schema-probe', 3, 'Иванов', 'Иван', repeat('я', 501))",
        "23514",
    )
    .await?;

    expect_sqlstate(
        &mut tx,
        "duplicate_greeting",
        "INSERT INTO greetings
            (campaign_id, slot_number, surname, first_name, message)\n         VALUES ('pg1-schema-probe', 1, 'Иванов', 'Иван', 'duplicate')",
        "23505",
    )
    .await?;

    expect_sqlstate(
        &mut tx,
        "self_like",
        "INSERT INTO greeting_likes (campaign_id, target_number, voter_number)
         VALUES ('pg1-schema-probe', 1, 1)",
        "23514",
    )
    .await?;

    sqlx::query(
        "INSERT INTO invitations
            (campaign_id, slot_number, token_hash, activated_at, deactivated_at)
         VALUES ('pg1-schema-probe', 3, repeat('f', 64), now(), now())",
    )
    .execute(&mut *tx)
    .await?;

    expect_sqlstate(
        &mut tx,
        "revoked_after_activation",
        "INSERT INTO invitations
            (campaign_id, slot_number, token_hash, activated_at, revoked_at)
         VALUES ('pg1-schema-probe', 3, repeat('f', 64), now(), now())",
        "23514",
    )
    .await?;

    expect_sqlstate(
        &mut tx,
        "deactivation_before_activation",
        "INSERT INTO invitations
            (campaign_id, slot_number, token_hash, created_at, activated_at, deactivated_at)
         VALUES
            ('pg1-schema-probe', 4, repeat('c', 64),
             now() - interval '1 day', now() - interval '1 hour', now() - interval '2 hours')",
        "23514",
    )
    .await?;

    expect_sqlstate(
        &mut tx,
        "session_expiry_before_creation",
        "INSERT INTO auth_sessions
            (id, role, admin_subject, csrf_hash, created_at, expires_at)
         VALUES
            (repeat('e', 64), 'admin', 'admin', repeat('f', 64), now(), now() - interval '1 second')",
        "23514",
    )
    .await?;

    expect_sqlstate(
        &mut tx,
        "incomplete_session",
        "INSERT INTO auth_sessions
            (id, role, campaign_id, participant_number, csrf_hash, expires_at)
         VALUES
            (repeat('c', 64), 'participant', 'pg1-schema-probe', NULL,
             repeat('d', 64), now() + interval '1 hour')",
        "23514",
    )
    .await?;

    expect_sqlstate(
        &mut tx,
        "orphan_greeting",
        "INSERT INTO greetings
            (campaign_id, slot_number, surname, first_name, message)
         VALUES ('pg1-schema-probe', 4, 'Сидоров', 'Сидор', 'orphan')",
        "23503",
    )
    .await?;

    sqlx::query(
        "INSERT INTO greeting_likes (campaign_id, target_number, voter_number) VALUES
            ('pg1-schema-probe', 1, 2),
            ('pg1-schema-probe', 2, 1)",
    )
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO auth_sessions
            (id, role, campaign_id, participant_number, csrf_hash, created_at, expires_at)
         VALUES
            (repeat('1', 64), 'participant', 'pg1-schema-probe', 2,
             repeat('2', 64), now(), now() + interval '1 day')",
    )
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO auth_sessions
            (id, role, campaign_id, participant_number, csrf_hash, created_at, expires_at)
         VALUES
            (repeat('5', 64), 'participant', 'pg1-schema-probe', 1,
             repeat('6', 64), now(), now() + interval '1 day')",
    )
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO auth_sessions
            (id, role, admin_subject, csrf_hash, created_at, expires_at)
         VALUES
            (repeat('3', 64), 'admin', 'admin', repeat('4', 64),
             now(), now() + interval '1 day')",
    )
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO auth_sessions
            (id, role, campaign_id, participant_number, csrf_hash, created_at, expires_at, revoked_at)
         VALUES
            (repeat('7', 64), 'participant', 'pg1-schema-probe', 1,
             repeat('8', 64), now() - interval '2 days', now() - interval '1 day', NULL),
            (repeat('9', 64), 'participant', 'pg1-schema-probe', 1,
             repeat('a', 64), now() - interval '2 days', now() + interval '1 day',
             now() - interval '1 day')",
    )
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "INSERT INTO event_outbox (campaign_id, event_type, payload)
         VALUES ('pg1-schema-probe', 'probe', '{\"campaign_id\":\"pg1-schema-probe\"}'::jsonb)",
    )
    .execute(&mut *tx)
    .await?;

    let valid_like_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM greeting_likes
         WHERE campaign_id = 'pg1-schema-probe' AND target_number = 1 AND voter_number = 2",
    )
    .fetch_one(&mut *tx)
    .await?;
    if valid_like_count != 1 {
        bail!("expected one valid cross-participant like, found {valid_like_count}");
    }

    expect_sqlstate(
        &mut tx,
        "duplicate_like",
        "INSERT INTO greeting_likes (campaign_id, target_number, voter_number)\n         VALUES ('pg1-schema-probe', 1, 2)",
        "23505",
    )
    .await?;

    sqlx::query(
        "DELETE FROM invitations
         WHERE campaign_id = 'pg1-schema-probe' AND slot_number = 2",
    )
    .execute(&mut *tx)
    .await?;

    let invitation_cascade_counts: (i64, i64, i64) = sqlx::query_as(
        "SELECT
            (SELECT count(*) FROM greetings WHERE campaign_id = 'pg1-schema-probe' AND slot_number = 2),
            (SELECT count(*) FROM auth_sessions WHERE id = repeat('1', 64)),
            (SELECT count(*) FROM greeting_likes WHERE campaign_id = 'pg1-schema-probe' AND (voter_number = 2 OR target_number = 2))",
    )
    .fetch_one(&mut *tx)
    .await?;
    if invitation_cascade_counts != (0, 0, 0) {
        bail!("invitation cascade failed to remove greeting/session/voter-like: {invitation_cascade_counts:?}");
    }

    let admin_session_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM auth_sessions WHERE id = repeat('3', 64)")
            .fetch_one(&mut *tx)
            .await?;
    if admin_session_count != 1 {
        bail!("campaign-scoped invitation deletion unexpectedly removed an admin session");
    }

    let revoked_sessions: i64 = sqlx::query_scalar(
        "WITH deleted AS (
            DELETE FROM auth_sessions
            WHERE revoked_at IS NOT NULL
            RETURNING id
         )
         SELECT count(*) FROM deleted",
    )
    .fetch_one(&mut *tx)
    .await?;
    let expired_sessions: i64 = sqlx::query_scalar(
        "WITH deleted AS (
            DELETE FROM auth_sessions
            WHERE revoked_at IS NULL AND expires_at <= now()
            RETURNING id
         )
         SELECT count(*) FROM deleted",
    )
    .fetch_one(&mut *tx)
    .await?;
    let pruned_sessions = revoked_sessions + expired_sessions;
    if pruned_sessions != 2 {
        bail!("session cleanup should remove exactly one expired and one revoked session, removed {pruned_sessions}");
    }

    let remaining_probe_sessions: (i64, i64, i64) = sqlx::query_as(
        "SELECT
            (SELECT count(*) FROM auth_sessions WHERE id = repeat('7', 64)),
            (SELECT count(*) FROM auth_sessions WHERE id = repeat('9', 64)),
            (SELECT count(*) FROM auth_sessions WHERE id = repeat('5', 64))",
    )
    .fetch_one(&mut *tx)
    .await?;
    if remaining_probe_sessions != (0, 0, 1) {
        bail!("session cleanup removed a live session or retained an inactive one: {remaining_probe_sessions:?}");
    }

    sqlx::query("DELETE FROM campaigns WHERE id = 'pg1-schema-probe'")
        .execute(&mut *tx)
        .await?;

    let campaign_cascade_counts: (i64, i64, i64, i64, i64) = sqlx::query_as(
        "SELECT
            (SELECT count(*) FROM invitations WHERE campaign_id = 'pg1-schema-probe'),
            (SELECT count(*) FROM greetings WHERE campaign_id = 'pg1-schema-probe'),
            (SELECT count(*) FROM greeting_likes WHERE campaign_id = 'pg1-schema-probe'),
            (SELECT count(*) FROM auth_sessions WHERE id = repeat('5', 64)),
            (SELECT count(*) FROM event_outbox WHERE payload->>'campaign_id' = 'pg1-schema-probe')",
    )
    .fetch_one(&mut *tx)
    .await?;
    if campaign_cascade_counts != (0, 0, 0, 0, 1) {
        bail!("campaign cascade did not clean dependent rows while preserving the outbox event: {campaign_cascade_counts:?}");
    }

    let preserved_outbox_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM event_outbox
         WHERE campaign_id IS NULL AND payload->>'campaign_id' = 'pg1-schema-probe'",
    )
    .fetch_one(&mut *tx)
    .await?;
    if preserved_outbox_count != 1 {
        bail!("campaign deletion discarded a durable outbox event");
    }

    let admin_session_after_campaign_delete: i64 =
        sqlx::query_scalar("SELECT count(*) FROM auth_sessions WHERE id = repeat('3', 64)")
            .fetch_one(&mut *tx)
            .await?;
    if admin_session_after_campaign_delete != 1 {
        bail!("campaign deletion unexpectedly removed the global admin session");
    }

    tx.rollback().await?;
    Ok(())
}

async fn verify_pg2_repository(pool: &sqlx::PgPool) -> Result<()> {
    let store = PgStore::new(pool.clone());
    store.ping().await?;
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    let campaign_id = format!("pg2-repository-probe-{nonce}");
    let invitations: Vec<(i16, String)> = (1..=7)
        .map(|slot| (slot, format!("{:064x}", 100 + slot)))
        .collect();

    store
        .create_campaign_with_invitations(&campaign_id, "PG2 repository probe", &invitations)
        .await?;

    let mut outbox_listener = PgListener::connect_with(pool).await?;
    outbox_listener.listen(OUTBOX_CHANNEL).await?;
    let (outbox_sender, mut outbox_receiver) = broadcast::channel(16);
    let outbox_dispatcher = PgOutboxDispatcher::new(pool.clone());

    // A notification queued in a rolled-back transaction must never wake the dispatcher.
    let mut rolled_back = pool.begin().await?;
    sqlx::query(
        "INSERT INTO event_outbox (campaign_id, event_type, payload) \
         VALUES ($1, 'probe_rollback', jsonb_build_object('campaign_id', $1))",
    )
    .bind(&campaign_id)
    .execute(&mut *rolled_back)
    .await?;
    sqlx::query("SELECT pg_notify($1, 'rolled-back')")
        .bind(OUTBOX_CHANNEL)
        .execute(&mut *rolled_back)
        .await?;
    rolled_back.rollback().await?;
    if tokio::time::timeout(
        std::time::Duration::from_millis(100),
        outbox_listener.recv(),
    )
    .await
    .is_ok()
    {
        bail!("PostgreSQL delivered an outbox notification for a rolled-back transaction");
    }

    for (slot, token_hash) in &invitations {
        let created_at = Utc::now();
        let session = NewParticipantSession {
            id: format!("{:064x}", 1_000 + slot),
            csrf_hash: format!("{:064x}", 2_000 + slot),
            created_at,
            expires_at: created_at + Duration::days(30),
        };
        let exchanged = store.exchange_invitation(token_hash, &session).await?;
        if exchanged != Some(*slot) {
            bail!("PG2 invitation exchange failed for participant {slot}: {exchanged:?}");
        }
        if *slot == 1 {
            let rotated_at = Utc::now();
            let rotated_session = NewParticipantSession {
                id: format!("{:064x}", 3_000 + slot),
                csrf_hash: format!("{:064x}", 4_000 + slot),
                created_at: rotated_at,
                expires_at: rotated_at + Duration::days(30),
            };
            if store
                .exchange_invitation(token_hash, &rotated_session)
                .await?
                != Some(*slot)
            {
                bail!("PG2 activated invitation could not be exchanged again");
            }
            let old_session_revoked: bool = sqlx::query_scalar(
                "SELECT revoked_at IS NOT NULL FROM auth_sessions WHERE id = $1",
            )
            .bind(&session.id)
            .fetch_one(pool)
            .await?;
            if !old_session_revoked {
                bail!("PG2 invitation re-exchange did not revoke the previous participant session");
            }

            let notification =
                tokio::time::timeout(std::time::Duration::from_secs(2), outbox_listener.recv())
                    .await
                    .context("timed out waiting for session revocation outbox notification")??;
            let notified_id: i64 = notification.payload().parse()?;
            if !outbox_dispatcher
                .dispatch_pending_once(&outbox_sender)
                .await?
            {
                bail!("outbox dispatcher found no pending session revocation event");
            }
            let event =
                tokio::time::timeout(std::time::Duration::from_secs(2), outbox_receiver.recv())
                    .await
                    .context("timed out waiting for session revocation broadcast")??;
            let _sse_event = event.to_sse_event()?;
            if event.id != notified_id
                || event.event_type != "session_revoked"
                || !event.targets_session(&session.id)
                || event.belongs_to_campaign(&campaign_id)
                || event.payload
                    != serde_json::json!({
                        "target_session_id": session.id,
                        "reason": "replaced",
                    })
            {
                bail!(
                    "session revocation event was not addressed exclusively to the previous session: id={} notified_id={} type={} payload={}",
                    event.id,
                    notified_id,
                    event.event_type,
                    event.payload
                );
            }
        }

        let submitted = store
            .submit_greeting(
                &campaign_id,
                *slot,
                &format!("Surname {slot}"),
                &format!("First {slot}"),
                &format!("Greeting {slot}"),
                (*slot == 1).then_some("avatar-probe.png"),
            )
            .await?;
        if !submitted {
            bail!("PG2 greeting submission failed for participant {slot}");
        }
        if *slot == 1 {
            let notification =
                tokio::time::timeout(std::time::Duration::from_secs(2), outbox_listener.recv())
                    .await
                    .context("timed out waiting for committed PostgreSQL outbox notification")??;
            let notified_id: i64 = notification.payload().parse()?;
            if !outbox_dispatcher
                .dispatch_pending_once(&outbox_sender)
                .await?
            {
                bail!("outbox dispatcher found no pending event after a committed greeting");
            }
            let event =
                tokio::time::timeout(std::time::Duration::from_secs(2), outbox_receiver.recv())
                    .await
                    .context("timed out waiting for local outbox broadcast")??;
            let _sse_event = event.to_sse_event()?;
            if !event.belongs_to_campaign(&campaign_id)
                || event.belongs_to_campaign("another-campaign")
            {
                bail!("outbox event campaign scope is incorrect");
            }
            if event.id != notified_id
                || event.event_type != "greeting_submitted"
                || event.payload
                    != serde_json::json!({
                        "campaign_id": campaign_id,
                        "ornament_number": *slot,
                    })
            {
                bail!(
                    "dispatched outbox event mismatch: id={} notified_id={} type={} payload={}",
                    event.id,
                    notified_id,
                    event.event_type,
                    event.payload
                );
            }
            let dispatched_at: Option<chrono::DateTime<Utc>> =
                sqlx::query_scalar("SELECT dispatched_at FROM event_outbox WHERE id = $1")
                    .bind(event.id)
                    .fetch_one(pool)
                    .await?;
            if dispatched_at.is_none() {
                bail!("outbox event was broadcast but not marked dispatched");
            }
            if outbox_dispatcher
                .dispatch_pending_once(&outbox_sender)
                .await?
            {
                bail!("outbox dispatcher redelivered an event already marked dispatched");
            }

            // Simulate a missed NOTIFY or a process restart: the polling fallback
            // must discover a committed pending row without any notification.
            let (poll_sender, mut poll_receiver) = broadcast::channel(4);
            let polling_dispatcher = PgOutboxDispatcher::new(pool.clone())
                .with_poll_interval(std::time::Duration::from_millis(50));
            let polling_task = tokio::spawn(polling_dispatcher.run(poll_sender));
            sqlx::query(
                "INSERT INTO event_outbox (campaign_id, event_type, payload) \
                 VALUES ($1, 'probe_missed_notify', jsonb_build_object('campaign_id', $1))",
            )
            .bind(&campaign_id)
            .execute(pool)
            .await?;
            let recovered =
                tokio::time::timeout(std::time::Duration::from_secs(2), poll_receiver.recv())
                    .await
                    .context("polling dispatcher failed to recover an event without NOTIFY")??;
            if recovered.event_type != "probe_missed_notify"
                || recovered
                    .payload
                    .get("campaign_id")
                    .and_then(serde_json::Value::as_str)
                    != Some(campaign_id.as_str())
            {
                bail!("polling fallback did not recover the missed-notification event");
            }
            tokio::time::timeout(std::time::Duration::from_secs(2), async {
                loop {
                    let dispatched: bool = sqlx::query_scalar(
                        "SELECT dispatched_at IS NOT NULL FROM event_outbox WHERE id = $1",
                    )
                    .bind(recovered.id)
                    .fetch_one(pool)
                    .await?;
                    if dispatched {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                }
                Ok::<(), anyhow::Error>(())
            })
            .await
            .context("polling dispatcher did not mark the recovered event")??;
            polling_task.abort();

            // Simulate a crash after broadcast but before marking dispatched:
            // the stable event ID allows consumers to recognize the duplicate.
            sqlx::query("UPDATE event_outbox SET dispatched_at = NULL WHERE id = $1")
                .bind(recovered.id)
                .execute(pool)
                .await?;
            if !outbox_dispatcher
                .dispatch_pending_once(&outbox_sender)
                .await?
            {
                bail!("outbox dispatcher did not replay an unmarked event");
            }
            let duplicate = outbox_receiver.recv().await?;
            if duplicate.id != recovered.id {
                bail!("outbox crash-window replay changed the stable event ID");
            }
        }
        if store
            .submit_greeting(
                &campaign_id,
                *slot,
                "Duplicate",
                "Submission",
                "Must not replace the first greeting",
                None,
            )
            .await?
        {
            bail!("PG2 accepted a duplicate greeting for participant {slot}");
        }

        let outbox_count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM event_outbox WHERE campaign_id = $1 AND event_type = 'greeting_submitted'",
        )
        .bind(&campaign_id)
        .fetch_one(pool)
        .await?;
        if outbox_count != i64::from(*slot) {
            bail!(
                "duplicate submission emitted an outbox event or a successful greeting missed one"
            );
        }
        if *slot > 1 {
            if !outbox_dispatcher
                .dispatch_pending_once(&outbox_sender)
                .await?
            {
                bail!("outbox dispatcher missed a later committed greeting");
            }
            let event = outbox_receiver.recv().await?;
            if event.event_type != "greeting_submitted"
                || event
                    .payload
                    .get("ornament_number")
                    .and_then(serde_json::Value::as_i64)
                    != Some(i64::from(*slot))
            {
                bail!("outbox dispatcher delivered the wrong greeting order/payload");
            }
        }
    }

    let campaign = store
        .get_campaign(&campaign_id)
        .await?
        .context("PG2 campaign read projection was missing")?;
    if campaign.status != "active"
        || campaign.phase != "writing"
        || campaign.participant_count != 7
        || campaign.submitted_count != 7
    {
        bail!("PG2 campaign summary returned unexpected state/counts: {campaign:?}");
    }
    if store.list_campaign_invitations(&campaign_id).await?.len() != 7 {
        bail!("PG2 invitation listing returned an unexpected number of slots");
    }
    if store
        .list_campaigns()
        .await?
        .iter()
        .all(|item| item.id != campaign_id)
    {
        bail!("PG2 campaign list omitted the created campaign");
    }
    if store
        .list_campaign_greetings(&campaign_id, Some(1))
        .await?
        .len()
        != 7
        || store.list_campaign_participants(&campaign_id).await?.len() != 7
    {
        bail!("PG2 campaign greeting/participant projections returned unexpected rows");
    }

    store
        .add_invitations(&campaign_id, &[(8, format!("{:064x}", 108))])
        .await?;
    let created_at = Utc::now();
    let extra_session = NewParticipantSession {
        id: format!("{:064x}", 1_008),
        csrf_hash: format!("{:064x}", 2_008),
        created_at,
        expires_at: created_at + Duration::days(30),
    };
    if store
        .exchange_invitation(&format!("{:064x}", 108), &extra_session)
        .await?
        != Some(8)
    {
        bail!("PG2 invitation batch extension or exchange failed");
    }
    if !store
        .submit_greeting(&campaign_id, 8, "Surname 8", "First 8", "Greeting 8", None)
        .await?
    {
        bail!("PG2 greeting submission for the added invitation failed");
    }
    if !outbox_dispatcher
        .dispatch_pending_once(&outbox_sender)
        .await?
    {
        bail!("outbox dispatcher missed the greeting for the added invitation");
    }
    let extra_event = outbox_receiver.recv().await?;
    if extra_event.event_type != "greeting_submitted"
        || extra_event
            .payload
            .get("ornament_number")
            .and_then(serde_json::Value::as_i64)
            != Some(8)
    {
        bail!("outbox dispatcher delivered the wrong added-invitation greeting");
    }

    let campaign = store
        .get_campaign(&campaign_id)
        .await?
        .context("PG2 campaign read projection disappeared after invitation extension")?;
    if campaign.participant_count != 8
        || campaign.submitted_count != 8
        || store.list_campaign_invitations(&campaign_id).await?.len() != 8
    {
        bail!("PG2 campaign summary did not include the additional participant: {campaign:?}");
    }

    store
        .add_invitations(
            &campaign_id,
            &[(9, format!("{:064x}", 109)), (10, format!("{:064x}", 110))],
        )
        .await?;

    // Two simultaneous submits for one participant must create exactly one greeting and outbox event.
    store
        .add_invitations(&campaign_id, &[(12, format!("{:064x}", 112))])
        .await?;
    let concurrent_created_at = Utc::now();
    let concurrent_session = NewParticipantSession {
        id: format!("{:064x}", 1_012),
        csrf_hash: format!("{:064x}", 2_012),
        created_at: concurrent_created_at,
        expires_at: concurrent_created_at + Duration::days(30),
    };
    if store
        .exchange_invitation(&format!("{:064x}", 112), &concurrent_session)
        .await?
        != Some(12)
    {
        bail!("PG5 concurrent greeting fixture invitation could not be activated");
    }
    let (first_submit, second_submit) = tokio::join!(
        store.submit_greeting(
            &campaign_id,
            12,
            "Concurrent",
            "First",
            "First concurrent greeting",
            None,
        ),
        store.submit_greeting(
            &campaign_id,
            12,
            "Concurrent",
            "Second",
            "Second concurrent greeting",
            None,
        ),
    );
    let first_submit = first_submit?;
    let second_submit = second_submit?;
    if first_submit == second_submit {
        bail!("PG5 concurrent greeting submissions did not produce exactly one winner");
    }
    let concurrent_greetings: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM greetings WHERE campaign_id = $1 AND slot_number = 12",
    )
    .bind(&campaign_id)
    .fetch_one(pool)
    .await?;
    let concurrent_events: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM event_outbox WHERE campaign_id = $1 AND event_type = 'greeting_submitted' AND payload->>'ornament_number' = '12'",
    )
    .bind(&campaign_id)
    .fetch_one(pool)
    .await?;
    if concurrent_greetings != 1 || concurrent_events != 1 {
        bail!(
            "PG5 concurrent greeting race persisted {concurrent_greetings} greetings and {concurrent_events} events; expected one of each"
        );
    }
    if !outbox_dispatcher
        .dispatch_pending_once(&outbox_sender)
        .await?
    {
        bail!("PG5 concurrent greeting did not produce a dispatchable outbox event");
    }
    let concurrent_event = outbox_receiver.recv().await?;
    if concurrent_event.event_type != "greeting_submitted"
        || concurrent_event
            .payload
            .get("ornament_number")
            .and_then(serde_json::Value::as_i64)
            != Some(12)
    {
        bail!("PG5 concurrent greeting dispatched an unexpected event");
    }
    let race_created_at = Utc::now();
    let race_session = NewParticipantSession {
        id: format!("{:064x}", 1_009),
        csrf_hash: format!("{:064x}", 2_009),
        created_at: race_created_at,
        expires_at: race_created_at + Duration::days(30),
    };
    let race_token_hash = format!("{:064x}", 109);
    let (race_exchange, race_revoke) = tokio::join!(
        store.exchange_invitation(&race_token_hash, &race_session),
        store.revoke_invitation(&campaign_id, 9),
    );
    let race_exchange = race_exchange?;
    let race_revoke = race_revoke?;
    if race_exchange.is_some() == race_revoke {
        bail!("PG2 revoke/exchange race did not produce exactly one winner");
    }

    if !store.revoke_invitation(&campaign_id, 10).await? {
        bail!("PG2 failed to revoke an unused invitation before reissue");
    }
    if !store
        .reissue_invitation(&campaign_id, 10, &format!("{:064x}", 910))
        .await?
    {
        bail!("PG2 failed to reissue a revoked invitation");
    }
    if store
        .exchange_invitation(&format!("{:064x}", 110), &race_session)
        .await?
        .is_some()
    {
        bail!("PG2 accepted the old token after invitation reissue");
    }
    let reissue_created_at = Utc::now();
    let reissue_session = NewParticipantSession {
        id: format!("{:064x}", 1_010),
        csrf_hash: format!("{:064x}", 2_010),
        created_at: reissue_created_at,
        expires_at: reissue_created_at + Duration::days(30),
    };
    if store
        .exchange_invitation(&format!("{:064x}", 910), &reissue_session)
        .await?
        != Some(10)
    {
        bail!("PG2 did not accept the replacement invitation token");
    }

    store
        .add_invitations(&campaign_id, &[(11, format!("{:064x}", 111))])
        .await?;
    sqlx::query(
        "UPDATE invitations SET deactivated_at = now() WHERE campaign_id = $1 AND slot_number = 11",
    )
    .bind(&campaign_id)
    .execute(pool)
    .await?;

    if !matches!(
        store.toggle_greeting_like(&campaign_id, 1, 2).await?,
        christmas_greetings::postgres::store::ToggleGreetingLikeOutcome::VotingUnavailable
    ) {
        bail!(
            "PG2 did not reject a like with the voting-unavailable outcome before the voting phase"
        );
    }

    sqlx::query("UPDATE campaigns SET phase = 'voting' WHERE id = $1")
        .bind(&campaign_id)
        .execute(pool)
        .await?;

    let campaign = store
        .get_campaign(&campaign_id)
        .await?
        .context("PG2 campaign disappeared after voting phase transition")?;
    let voting_reentry_at = Utc::now();
    let voting_reentry = NewParticipantSession {
        id: format!("{:064x}", nonce + 5_001),
        csrf_hash: format!("{:064x}", nonce + 5_002),
        created_at: voting_reentry_at,
        expires_at: voting_reentry_at + Duration::days(30),
    };
    if store
        .exchange_invitation(&format!("{:064x}", 101), &voting_reentry)
        .await?
        != Some(1)
    {
        bail!("PG2 activated participant could not re-enter during voting");
    }
    if store
        .exchange_invitation(&format!("{:064x}", 111), &voting_reentry)
        .await?
        .is_some()
    {
        bail!("PG2 unactivated participant was allowed to enter during voting");
    }
    if campaign.phase != "voting" {
        bail!("PG2 campaign phase projection did not report voting: {campaign:?}");
    }

    let attempts = tokio::join!(
        store.toggle_greeting_like(&campaign_id, 1, 2),
        store.toggle_greeting_like(&campaign_id, 1, 3),
        store.toggle_greeting_like(&campaign_id, 1, 4),
        store.toggle_greeting_like(&campaign_id, 1, 5),
        store.toggle_greeting_like(&campaign_id, 1, 6),
        store.toggle_greeting_like(&campaign_id, 1, 7),
        store.toggle_greeting_like(&campaign_id, 1, 8),
    );
    let outcomes = vec![
        attempts.0, attempts.1, attempts.2, attempts.3, attempts.4, attempts.5, attempts.6,
    ];
    let accepted = outcomes
        .iter()
        .filter(|result| {
            matches!(
                result,
                Ok(christmas_greetings::postgres::store::ToggleGreetingLikeOutcome::Updated { .. })
            )
        })
        .count();
    if accepted != 5 {
        bail!("PG2 concurrent voting budget accepted {accepted} likes; expected exactly 5");
    }
    let rejected = outcomes
        .iter()
        .filter(|result| {
            matches!(
                result,
                Ok(christmas_greetings::postgres::store::ToggleGreetingLikeOutcome::LikeLimitReached)
            )
        })
        .count();
    if rejected != 2 {
        bail!("PG2 concurrent voting budget rejected {rejected} likes; expected exactly 2");
    }
    for result in outcomes {
        result?;
    }

    let persisted_likes: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM greeting_likes WHERE campaign_id = $1 AND voter_number = 1",
    )
    .bind(&campaign_id)
    .fetch_one(pool)
    .await?;
    if persisted_likes != 5 {
        bail!("PG2 concurrent voting persisted {persisted_likes} likes; expected exactly 5");
    }
    let projected_greetings = store.list_campaign_greetings(&campaign_id, Some(1)).await?;
    let liked_by_voter = projected_greetings
        .iter()
        .filter(|greeting| greeting.liked_by_me)
        .count();
    if liked_by_voter != 5 {
        bail!("PG2 greeting projection reported {liked_by_voter} likes by voter 1; expected exactly 5");
    }

    // A phase-changing UPDATE must wait for in-flight operations that hold
    // the campaign FOR SHARE lock. This is the serialization boundary used by
    // submit/exchange/like transactions before the phase workflow is introduced.
    let mut phase_guard = pool.begin().await?;
    sqlx::query("SELECT id FROM campaigns WHERE id = $1 FOR SHARE")
        .bind(&campaign_id)
        .fetch_one(&mut *phase_guard)
        .await?;
    let mut phase_writer = pool.begin().await?;
    sqlx::query("SET LOCAL lock_timeout = '100ms'")
        .execute(&mut *phase_writer)
        .await?;
    let blocked_update = sqlx::query("UPDATE campaigns SET phase = 'presentation' WHERE id = $1")
        .bind(&campaign_id)
        .execute(&mut *phase_writer)
        .await;
    let blocked_code = blocked_update
        .as_ref()
        .err()
        .and_then(|error| error.as_database_error())
        .and_then(|error| error.code());
    if blocked_code.as_deref() != Some("55P03") {
        phase_writer.rollback().await?;
        bail!("PG2 phase update did not wait on the campaign FOR SHARE lock: {blocked_update:?}");
    }
    phase_writer.rollback().await?;
    phase_guard.commit().await?;
    sqlx::query("UPDATE campaigns SET phase = 'presentation' WHERE id = $1")
        .bind(&campaign_id)
        .execute(pool)
        .await?;
    let serialized_phase: String = sqlx::query_scalar("SELECT phase FROM campaigns WHERE id = $1")
        .bind(&campaign_id)
        .fetch_one(pool)
        .await?;
    if serialized_phase != "presentation" {
        bail!("PG2 phase update did not complete after releasing the campaign lock");
    }
    let presentation_reentry_at = Utc::now();
    let presentation_reentry = NewParticipantSession {
        id: format!("{:064x}", nonce + 5_003),
        csrf_hash: format!("{:064x}", nonce + 5_004),
        created_at: presentation_reentry_at,
        expires_at: presentation_reentry_at + Duration::days(30),
    };
    if store
        .exchange_invitation(&format!("{:064x}", 101), &presentation_reentry)
        .await?
        != Some(1)
    {
        bail!("PG2 activated participant could not re-enter during presentation");
    }
    if store
        .exchange_invitation(&format!("{:064x}", 111), &presentation_reentry)
        .await?
        .is_some()
    {
        bail!("PG2 deactivated participant was allowed to enter during presentation");
    }

    let replacement_hash = format!("{:064x}", 9_111);
    if !store
        .reissue_invitation(&campaign_id, 1, &replacement_hash)
        .await?
    {
        bail!("PG2 administrator could not reissue an activated invitation during presentation");
    }
    let active_session_revoked: bool =
        sqlx::query_scalar("SELECT revoked_at IS NOT NULL FROM auth_sessions WHERE id = $1")
            .bind(&presentation_reentry.id)
            .fetch_one(pool)
            .await?;
    if !active_session_revoked {
        bail!("PG2 emergency invitation reissue did not revoke the active participant session");
    }
    if store
        .exchange_invitation(&format!("{:064x}", 101), &presentation_reentry)
        .await?
        .is_some()
    {
        bail!("PG2 old invitation token remained valid after emergency reissue");
    }
    let replacement_session_at = Utc::now();
    let replacement_session = NewParticipantSession {
        id: format!("{:064x}", nonce + 5_005),
        csrf_hash: format!("{:064x}", nonce + 5_006),
        created_at: replacement_session_at,
        expires_at: replacement_session_at + Duration::days(30),
    };
    if store
        .exchange_invitation(&replacement_hash, &replacement_session)
        .await?
        != Some(1)
    {
        bail!("PG2 replacement invitation did not permit activated participant re-entry");
    }

    let admin_created_at = Utc::now();
    let admin_session = NewAdminSession {
        id: format!("{:064x}", nonce + 9_999),
        admin_subject: "pg2-probe-admin".to_owned(),
        csrf_hash: format!("{:064x}", nonce + 8_888),
        created_at: admin_created_at,
        expires_at: admin_created_at + Duration::hours(8),
    };
    store.create_admin_session(&admin_session).await?;
    let loaded_admin = store
        .get_auth_session(&admin_session.id)
        .await?
        .context("PG2 administrator session was not persisted")?;
    if loaded_admin.role != "admin"
        || loaded_admin.admin_subject.as_deref() != Some("pg2-probe-admin")
    {
        bail!("PG2 administrator session was not loaded with its correct scope");
    }
    if !store.revoke_auth_session(&admin_session.id).await? {
        bail!("PG2 administrator session revocation did not update a row");
    }
    let revoked_session_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM auth_sessions WHERE revoked_at IS NOT NULL")
            .fetch_one(pool)
            .await?;
    if revoked_session_count != 5 {
        bail!(
            "PG2 session rotation and reissue left {revoked_session_count} revoked sessions; expected 5"
        );
    }
    if store.prune_auth_sessions(Utc::now()).await? != revoked_session_count as u64 {
        bail!("PG2 session pruning did not remove every revoked session");
    }

    let avatars = store
        .prepare_campaign_deletion(&campaign_id, "PG2 repository probe")
        .await?
        .context("PG2 campaign deletion preparation did not find the campaign")?;
    if avatars != vec!["avatar-probe.png".to_owned()] {
        bail!("PG2 campaign deletion did not preserve the avatar snapshot: {avatars:?}");
    }
    if store
        .prepare_campaign_deletion(&campaign_id, "PG2 repository probe")
        .await?
        != Some(avatars.clone())
    {
        bail!("PG2 campaign deletion retry changed the saved avatar snapshot");
    }
    if store.finalize_campaign_deletion(&campaign_id).await? {
        if store.get_campaign(&campaign_id).await?.is_some() {
            bail!("PG2 campaign deletion left the campaign record behind");
        }
    } else {
        bail!("PG2 campaign deletion finalization did not delete the campaign");
    }

    sqlx::query("DELETE FROM campaigns WHERE id = $1")
        .bind(&campaign_id)
        .execute(pool)
        .await?;
    Ok(())
}

async fn verify_representative_query_plans(pool: &sqlx::PgPool) -> Result<()> {
    // Verify index usability independently of the tiny fixture's row counts.
    let mut tx = pool.begin().await?;
    sqlx::query("SET LOCAL enable_seqscan = off")
        .execute(&mut *tx)
        .await?;
    let cases = [
        ("campaign invitation lookup", "EXPLAIN (FORMAT JSON) SELECT slot_number FROM invitations WHERE campaign_id = 'legacy-default' AND slot_number = 1", "invitations_pkey"),
        ("campaign greeting lookup", "EXPLAIN (FORMAT JSON) SELECT slot_number FROM greetings WHERE campaign_id = 'legacy-default' AND slot_number = 1", "greetings_pkey"),
        ("voter like-budget lookup", "EXPLAIN (FORMAT JSON) SELECT count(*) FROM greeting_likes WHERE campaign_id = 'legacy-default' AND voter_number = 1", "greeting_likes_campaign_voter_idx"),
        ("pending outbox polling", "EXPLAIN (FORMAT JSON) SELECT id FROM event_outbox WHERE dispatched_at IS NULL ORDER BY id LIMIT 100", "event_outbox_pending_idx"),
    ];
    for (label, statement, expected_index) in cases {
        let plan: serde_json::Value = sqlx::query_scalar(statement)
            .fetch_one(&mut *tx)
            .await
            .with_context(|| format!("explaining {label}"))?;
        let mut stack = vec![&plan];
        let mut found = false;
        while let Some(node) = stack.pop() {
            if node.get("Index Name").and_then(serde_json::Value::as_str) == Some(expected_index) {
                found = true;
                break;
            }
            if let Some(root_plan) = node.get("Plan") {
                stack.push(root_plan);
            }
            if let Some(children) = node.as_array() {
                stack.extend(children.iter());
            }
            if let Some(children) = node.get("Plans").and_then(serde_json::Value::as_array) {
                stack.extend(children.iter());
            }
        }
        if !found {
            bail!("{label} did not use index {expected_index}: {plan}");
        }
    }
    tx.rollback().await?;
    Ok(())
}
#[tokio::main]
async fn main() -> Result<()> {
    dotenvy::dotenv().ok();

    let pool = PgPoolConfig::from_env()?
        .connect_and_verify()
        .await
        .context("PostgreSQL connection or schema verification failed")?;

    verify_representative_query_plans(&pool)
        .await
        .context("PostgreSQL representative query-plan probe failed")?;
    verify_transactional_constraints(&pool)
        .await
        .context("PostgreSQL transactional constraint probe failed")?;
    verify_pg2_repository(&pool)
        .await
        .context("PostgreSQL PG2 repository probe failed")?;

    println!("SQLx connected to PostgreSQL 18.x; schema and transactional constraints verified");
    pool.close().await;
    Ok(())
}
