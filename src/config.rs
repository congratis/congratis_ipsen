use std::env;

#[derive(Clone, Debug)]
pub(crate) struct Config {
    pub(crate) host: String,
    pub(crate) port: u16,
    pub(crate) avatar_dir: String,
    pub(crate) cookie_secure: bool,
}

impl Config {
    pub(crate) fn from_env() -> anyhow::Result<Self> {
        let host = env::var("HOST").unwrap_or_else(|_| "0.0.0.0".to_owned());
        let port = env::var("PORT")
            .unwrap_or_else(|_| "8080".to_owned())
            .parse()?;
        let avatar_dir = env::var("AVATAR_DIR").unwrap_or_else(|_| "/data/avatars".to_owned());
        let cookie_secure = env::var("COOKIE_SECURE")
            .map(|value| value != "false")
            .unwrap_or(true);

        Ok(Self {
            host,
            port,
            avatar_dir,
            cookie_secure,
        })
    }
}
