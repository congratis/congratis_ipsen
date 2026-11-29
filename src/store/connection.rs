use anyhow::{Context, Result};
use reql::{cmd::connect::Options, r, Session};
use std::{env, time::Duration};

#[derive(Clone)]
pub(super) struct ConnectionConfig {
    host: String,
    port: u16,
    user: String,
    password: String,
}

impl ConnectionConfig {
    pub(super) fn from_env() -> Result<Self> {
        Ok(Self {
            host: env::var("RETHINKDB_HOST").unwrap_or_else(|_| "127.0.0.1".into()),
            port: env::var("RETHINKDB_PORT")
                .unwrap_or_else(|_| "28015".into())
                .parse()
                .context("RETHINKDB_PORT must be a valid TCP port")?,
            user: env::var("RETHINKDB_USER").unwrap_or_else(|_| "admin".into()),
            password: env::var("RETHINKDB_PASSWORD").unwrap_or_default(),
        })
    }

    pub(super) async fn connect(&self) -> Result<Session> {
        let options = Options::new()
            .host(self.host.clone())
            .port(self.port)
            .user(self.user.clone())
            .password(self.password.clone());
        Ok(
            tokio::time::timeout(Duration::from_secs(10), r.connect(options))
                .await
                .context("timed out connecting to RethinkDB")??,
        )
    }
}

