use anyhow::{Context, Result};
use christmas_greetings::postgres::PgPoolConfig;

#[tokio::main]
async fn main() -> Result<()> {
    dotenvy::dotenv().ok();

    let pool = PgPoolConfig::from_env()?
        .connect_and_verify()
        .await
        .context("PostgreSQL connection or schema verification failed")?;

    println!(
        "SQLx connected to PostgreSQL 18+; schema verified ({} required tables, latest migration applied)",
        6
    );
    pool.close().await;
    Ok(())
}
