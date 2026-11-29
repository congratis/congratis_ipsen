//! Маршруты (hash-роутинг).

use crate::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Route {
    Landing,
    Admin,
    Invitation(String),
}

impl Route {
    pub(crate) fn from_url(url: &str) -> Self {
        // routing::url() is the sole source of navigation state.
        let fragment = url
            .split_once('#')
            .map(|(_, fragment)| fragment)
            .unwrap_or_default();

        if let Some(token) = fragment.strip_prefix("invite=") {
            if !token.is_empty() {
                return Self::Invitation(token.to_owned());
            }
        }

        let path = fragment
            .split('?')
            .next()
            .unwrap_or_default()
            .trim_matches('/');

        match path {
            "admin" => Self::Admin,
            _ => Self::Landing,
        }
    }
}
