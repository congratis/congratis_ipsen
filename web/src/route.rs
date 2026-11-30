//! Маршруты (hash-роутинг).

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Route {
    Landing,
    Admin,
    Invitation(String),
}

/// Извлекает значение invite из URL, не навязывая формату токена правила поля ввода.
fn invitation_token(input: &str) -> Option<&str> {
    input
        .trim()
        .split(['#', '?', '&', '/'])
        .find_map(|part| part.strip_prefix("invite="))
        .filter(|token| !token.is_empty())
}

impl Route {
    pub(crate) fn from_url(url: &str) -> Self {
        if let Some(token) = invitation_token(url) {
            return Self::Invitation(token.to_owned());
        }

        let fragment = url
            .split_once('#')
            .map(|(_, fragment)| fragment)
            .unwrap_or_default();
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

#[cfg(test)]
mod tests {
    use super::Route;

    const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn route_accepts_opaque_invitation_tokens_from_urls() {
        assert_eq!(
            Route::from_url("/#invite=valid-invite-token"),
            Route::Invitation("valid-invite-token".to_owned())
        );
    }

    #[test]
    fn route_recognizes_invitation_and_admin_urls() {
        assert_eq!(
            Route::from_url(&format!("/#/invite={TOKEN}")),
            Route::Invitation(TOKEN.to_owned())
        );
        assert_eq!(Route::from_url("/#/admin"), Route::Admin);
        assert_eq!(Route::from_url("/"), Route::Landing);
    }
}
