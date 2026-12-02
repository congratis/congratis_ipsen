use anyhow::{bail, Context, Result};
use christmas_greetings::postgres::PgPoolConfig;
use sqlx::{Postgres, Transaction};

async fn expect_sqlstate(
    tx: &mut Transaction<'_, Postgres>,
    savepoint: &str,
    statement: &str,
    expected_code: &str,
) -> Result<()> {
    sqlx::query(&format!("SAVEPOINT {savepoint}"))
        .execute(&mut **tx)
        .await?;

    let error = sqlx::query(statement)
        .execute(&mut **tx)
        .await
        .context("statement unexpectedly succeeded")?
        .rows_affected();

    bail!("statement unexpectedly succeeded ({error} rows affected)");
}

async fn verify_transactional_constraints(pool: &sqlx::PgPool) -> Result<()> {
    let mut tx = pool.begin().await?;

    sqlx::query(
        "INSERT INTO campaigns (id, name) VALUES ('pg1-schema-probe', 'PG1 schema probe')",
    )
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
        "INSERT INTO greetings (campaign_id, slot_number, message) VALUES
            ('pg1-schema-probe', 1, 'first'),
            ('pg1-schema-probe', 2, 'second')",
    )
    .execute(&mut *tx)
    .await?;

    let duplicate_token = sqlx::query(
        "INSERT INTO invitations (campaign_id, slot_number, token_hash)
         VALUES ('pg1-schema-probe', 3, repeat('a', 64))",
    )
    .execute(&mut *tx)
    .await
    .expect_err("duplicate invitation token hash must be rejected");
    if duplicate_token
        .as_database_error()
        .and_then(|error| error.code())
        .as_deref()
        != Some("23505")
    {
        bail!("duplicate invitation token failed for an unexpected reason: {duplicate_token}");
    }

    sqlx::query(
        "INSERT INTO greeting_likes (campaign_id, target_number, voter_number)
         VALUES ('pg1-schema-probe', 1, 1)",
    )
    .execute(&mut *tx)
    .await
    .expect_err("self-likes must be rejected");

    let invalid_session = sqlx::query(
        "INSERT INTO auth_sessions
            (id, role, campaign_id, participant_number, csrf_hash, expires_at)
         VALUES
            (repeat('c', 64), 'participant', 'pg1-schema-probe', NULL,
             repeat('d', 64), now() + interval '1 hour')",
    )
    .execute(&mut *tx)
    .await
    .expect_err("participant sessions without a participant number must be rejected");
    if invalid_session
        .as_database_error()
        .and_then(|error| error.code())
        .as_deref()
        != Some("23514")
    {
        bail!("invalid participant session failed for an unexpected reason: {invalid_session}");
    }

    let missing_invitation = sqlx::query(
        "INSERT INTO greetings (campaign_id, slot_number, message)
         VALUES ('pg1-schema-probe', 3, 'orphan')",
    )
    .execute(&mut *tx)
    .await
    .expect_err("greetings without an invitation must be rejected");
    if missing_invitation
        .as_database_error()
        .and_then(|error| error.code())
        .as_deref()
        != Some("23503")
    {
        bail!("orphan greeting failed for an unexpected reason: {missing_invitation}");
    }

    sqlx::query(
        "INSERT INTO greeting_likes (campaign_id, target_number, voter_number)
         VALUES ('pg1-schema-probe', 1, 2)",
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

    verify_transactional_constraints(&pool)
        .await
        .context("PostgreSQL transactional constraint probe failed")?;

    println!(
        "SQLx connected to PostgreSQL 18+; schema and transactional constraints verified"
    );
    pool.close().await;
    Ok(())
}
