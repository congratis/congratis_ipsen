use argon2::password_hash::PasswordHash;
use std::env;

#[derive(Clone, Debug)]
pub(crate) struct Config {
    pub(crate) host: String,
    pub(crate) port: u16,
    pub(crate) avatar_dir: String,
    pub(crate) cookie_secure: bool,
    pub(crate) admin_username: String,
    pub(crate) admin_password_hash: String,
    pub(crate) trust_proxy: bool,
}

impl Config {
    pub(crate) fn from_env() -> anyhow::Result<Self> {
        let host = env::var("HOST").unwrap_or_else(|_| "0.0.0.0".to_owned());
        let port = env::var("PORT")
            .unwrap_or_else(|_| "8080".to_owned())
            .parse()?;
        let avatar_dir = env::var("AVATAR_DIR").unwrap_or_else(|_| "/data/avatars".to_owned());
        let admin_username = env::var("ADMIN_USERNAME")?;
        if admin_username.trim().is_empty() {
            anyhow::bail!("ADMIN_USERNAME must not be empty");
        }
        let encoded_password_hash = env::var("ADMIN_PASSWORD_HASH")?;
        PasswordHash::new(&encoded_password_hash)
            .map_err(|error| anyhow::anyhow!("ADMIN_PASSWORD_HASH is invalid: {error}"))?;
        let trust_proxy = env::var("TRUST_PROXY")
            .ok()
            .map(|value| value.parse::<bool>())
            .transpose()?
            .unwrap_or(false);
        let cookie_secure = env::var("COOKIE_SECURE")
            .map(|value| value != "false")
            .unwrap_or(true);

        Ok(Self {
            host,
            port,
            avatar_dir,
            cookie_secure,
            admin_username,
            admin_password_hash: encoded_password_hash,
            trust_proxy,
        })
    }
}
