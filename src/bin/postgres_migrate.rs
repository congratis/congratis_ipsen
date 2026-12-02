use anyhow::{Context, Result};
use christmas_greetings::postgres::MIGRATOR;
use sqlx::postgres::PgPoolOptions;

#[tokio::main]
async fn main() -> Result<()> {
    dotenvy::dotenv().ok();

    let database_url = std::env::var("DATABASE_URL")
        .context("DATABASE_URL must be set for PostgreSQL migrations")?;

    let pool = PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(std::time::Duration::from_secs(10))
        .connect(&database_url)
        .await
        .context("failed to connect to PostgreSQL with the migration role")?;

    MIGRATOR
        .run(&pool)
        .await
        .context("failed to apply PostgreSQL migrations")?;

    println!(
        "PostgreSQL migrations are up to date ({} embedded migration(s))",
        MIGRATOR.iter().count()
    );

    pool.close().await;
    Ok(())
}
