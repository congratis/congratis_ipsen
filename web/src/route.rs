//! Маршруты (hash-роутинг).

/// Через сколько миллисекунд бездействия экран приглашения возвращает на главную.
pub(crate) const INVITATION_TIMEOUT_MS: u32 = 15_000;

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

/// Извлекает приглашение из токена, URL-параметра или полной ссылки.
pub(crate) fn parse_invitation_input(input: &str) -> Option<String> {
    let input = input.trim();
    if input.is_empty() {
        return None;
    }

    let candidate = invitation_token(input)
        .or_else(|| (!input.contains(['#', '?', '&', '/'])).then_some(input))?;

    let token = candidate.trim();
    (token.len() == 64 && token.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .then(|| token.to_ascii_lowercase())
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
    use super::{parse_invitation_input, Route};

    const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn accepts_raw_invitation_token() {
        assert_eq!(parse_invitation_input(TOKEN), Some(TOKEN.to_owned()));
    }

    #[test]
    fn accepts_hash_and_query_invitation_links() {
        assert_eq!(
            parse_invitation_input(&format!("https://congratis.online/#invite={TOKEN}")),
            Some(TOKEN.to_owned())
        );
        assert_eq!(
            parse_invitation_input(&format!("https://congratis.online/#/invite={TOKEN}")),
            Some(TOKEN.to_owned())
        );
        assert_eq!(
            parse_invitation_input(&format!("https://congratis.online/?invite={TOKEN}")),
            Some(TOKEN.to_owned())
        );
    }

    #[test]
    fn trims_input_and_normalizes_hex_case() {
        let upper = TOKEN.to_ascii_uppercase();
        assert_eq!(
            parse_invitation_input(&format!("  {upper}\n")),
            Some(TOKEN.to_owned())
        );
    }

    #[test]
    fn rejects_empty_malformed_and_non_hex_tokens() {
        assert_eq!(parse_invitation_input("  "), None);
        assert_eq!(parse_invitation_input("invite=short"), None);
        assert_eq!(
            parse_invitation_input(
                "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdeg"
            ),
            None
        );
    }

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
