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

    println!("SQLx connected successfully to PostgreSQL (server_version_num={version_num})");
    pool.close().await;
    Ok(())
}
