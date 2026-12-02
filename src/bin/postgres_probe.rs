use anyhow::{bail, Context, Result};
use sqlx::PgPool;

#[tokio::main]
async fn main() -> Result<()> {
    let database_url = std::env::var("DATABASE_URL")
        .context("DATABASE_URL must be set for the PostgreSQL probe")?;
    let pool = PgPool::connect(&database_url)
        .await
        .context("failed to connect to PostgreSQL through SQLx")?;

    let version_num: i32 =
        sqlx::query_scalar("SELECT current_setting('server_version_num')::integer")
            .fetch_one(&pool)
            .await
            .context("failed to query PostgreSQL server version")?;

    if version_num < 180_000 {
        bail!("PostgreSQL 18 or newer is required; server_version_num={version_num}");
    }

    let missing_tables: Vec<String> = sqlx::query_scalar(
        "SELECT required.name \
         FROM unnest(ARRAY['campaigns', 'invitations', 'greetings', 'auth_sessions', \
                           'greeting_likes', 'event_outbox']::text[]) AS required(name) \
         WHERE to_regclass(format('public.%I', required.name)) IS NULL \
         ORDER BY required.name",
    )
    .fetch_all(&pool)
    .await
    .context("failed to verify the PostgreSQL schema")?;

    if !missing_tables.is_empty() {
        bail!(
            "PostgreSQL schema is incomplete; missing tables: {}",
            missing_tables.join(", ")
        );
    }

    let migration_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM _sqlx_migrations WHERE success")
            .fetch_one(&pool)
            .await
            .context("SQLx migration history is missing or unreadable")?;

    if migration_count < 1 {
        bail!("no successful SQLx migrations are recorded");
    }

    println!(
        "SQLx connected to PostgreSQL 18+; schema verified (server_version_num={version_num}, successful_migrations={migration_count})"
    );
    pool.close().await;
    Ok(())
}
