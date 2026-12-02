use std::{env, time::Duration};

use anyhow::{bail, Context, Result};
use sqlx::{migrate::Migrator, postgres::PgPoolOptions, PgPool};

pub static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

pub mod outbox;
pub mod store;

const REQUIRED_TABLES: [&str; 6] = [
    "campaigns",
    "invitations",
    "greetings",
    "auth_sessions",
    "greeting_likes",
    "event_outbox",
];

#[derive(Clone)]
pub struct PgPoolConfig {
    database_url: String,
    max_connections: u32,
    acquire_timeout: Duration,
}

impl PgPoolConfig {
    pub fn from_env() -> Result<Self> {
        let database_url =
            env::var("DATABASE_URL").context("DATABASE_URL must be set for PostgreSQL")?;
        if database_url.trim().is_empty() {
            bail!("DATABASE_URL must not be empty");
        }

        let max_connections = parse_bounded_env("DATABASE_MAX_CONNECTIONS", 10, 1, 50)?;
        let acquire_timeout_secs = parse_bounded_env("DATABASE_ACQUIRE_TIMEOUT_SECS", 10, 1, 120)?;

        Ok(Self {
            database_url,
            max_connections,
            acquire_timeout: Duration::from_secs(u64::from(acquire_timeout_secs)),
        })
    }

    pub async fn connect_and_verify(&self) -> Result<PgPool> {
        let pool = PgPoolOptions::new()
            .max_connections(self.max_connections)
            .acquire_timeout(self.acquire_timeout)
            .connect(&self.database_url)
            .await
            .context("failed to connect to PostgreSQL")?;
        if let Err(error) = verify_schema(&pool).await {
            pool.close().await;
            return Err(error);
        }
        Ok(pool)
    }
}

fn parse_bounded_env(name: &str, default: u32, min: u32, max: u32) -> Result<u32> {
    let configured = match env::var(name) {
        Ok(value) => Some(value),
        Err(env::VarError::NotPresent) => None,
        Err(error) => return Err(error).with_context(|| format!("failed to read {name}")),
    };

    parse_bounded_value(name, configured.as_deref(), default, min, max)
}

fn parse_bounded_value(
    name: &str,
    configured: Option<&str>,
    default: u32,
    min: u32,
    max: u32,
) -> Result<u32> {
    let value = match configured {
        Some(value) => value
            .parse::<u32>()
            .with_context(|| format!("{name} must be an integer"))?,
        None => default,
    };

    if !(min..=max).contains(&value) {
        bail!("{name} must be between {min} and {max}");
    }
    Ok(value)
}

pub async fn verify_schema(pool: &PgPool) -> Result<()> {
    let version_num: i32 =
        sqlx::query_scalar("SELECT current_setting('server_version_num')::integer")
            .fetch_one(pool)
            .await
            .context("failed to query PostgreSQL server version")?;

    if !(180_000..190_000).contains(&version_num) {
        bail!("PostgreSQL 18.x is required; server_version_num={version_num}");
    }

    let missing_tables: Vec<String> = sqlx::query_scalar(
        "SELECT required.name \
         FROM unnest($1::text[]) AS required(name) \
         WHERE to_regclass(format('public.%I', required.name)) IS NULL \
         ORDER BY required.name",
    )
    .bind(REQUIRED_TABLES.as_slice())
    .fetch_all(pool)
    .await
    .context("failed to verify the PostgreSQL schema tables")?;

    if !missing_tables.is_empty() {
        bail!(
            "PostgreSQL schema is incomplete; missing tables: {}",
            missing_tables.join(", ")
        );
    }

    let latest_migration = MIGRATOR
        .iter()
        .last()
        .context("no embedded PostgreSQL migrations were found")?;

    let latest_migration_applied: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM _sqlx_migrations WHERE version = $1 AND success)",
    )
    .bind(latest_migration.version)
    .fetch_one(pool)
    .await
    .context("SQLx migration history is missing or unreadable")?;

    if !latest_migration_applied {
        bail!(
            "latest SQLx migration {} has not been applied",
            latest_migration.version
        );
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::parse_bounded_value;

    #[test]
    fn bounded_config_uses_default_when_unset() {
        assert_eq!(parse_bounded_value("POOL", None, 10, 1, 50).unwrap(), 10);
    }

    #[test]
    fn bounded_config_accepts_inclusive_limits() {
        assert_eq!(
            parse_bounded_value("POOL", Some("1"), 10, 1, 50).unwrap(),
            1
        );
        assert_eq!(
            parse_bounded_value("POOL", Some("50"), 10, 1, 50).unwrap(),
            50
        );
    }

    #[test]
    fn bounded_config_rejects_non_integer_values() {
        let error = parse_bounded_value("POOL", Some("many"), 10, 1, 50).unwrap_err();
        assert!(error.to_string().contains("POOL must be an integer"));
    }

    #[test]
    fn bounded_config_rejects_values_outside_limits() {
        for value in ["0", "51"] {
            let error = parse_bounded_value("POOL", Some(value), 10, 1, 50).unwrap_err();
            assert!(error.to_string().contains("POOL must be between 1 and 50"));
        }
    }
}
