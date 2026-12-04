use hmac::{Hmac, Mac};
use rand::{rngs::OsRng, RngCore};
use sha2::{Digest, Sha256};
use std::sync::OnceLock;

pub(crate) fn random_secret() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    hex::encode(bytes)
}

pub(crate) fn digest(value: &str) -> String {
    hex::encode(Sha256::digest(value.as_bytes()))
}

const MIN_LINK_SECRET_LEN: usize = 32;

/// Серверный секрет для вычисляемых токенов приглашений (`INVITATION_LINK_SECRET`).
/// Без него токены остаются случайными, а ссылки нельзя восстановить после выдачи.
fn normalize_link_secret(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_owned())
        .filter(|value| value.len() >= MIN_LINK_SECRET_LEN)
}

pub(crate) fn link_secret() -> Option<&'static str> {
    static SECRET: OnceLock<Option<String>> = OnceLock::new();
    SECRET
        .get_or_init(|| normalize_link_secret(std::env::var("INVITATION_LINK_SECRET").ok()))
        .as_deref()
}

/// Детерминированный токен приглашения: HMAC-SHA256(secret, campaign, slot, epoch).
pub(crate) fn derive_invitation_token(
    secret: &str,
    campaign_id: &str,
    slot: i16,
    epoch: i32,
) -> String {
    let mut mac =
        Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("HMAC accepts keys of any length");
    mac.update(b"congratis/invitation/v1\0");
    mac.update(campaign_id.as_bytes());
    mac.update(&[0]);
    mac.update(&slot.to_be_bytes());
    mac.update(&epoch.to_be_bytes());
    hex::encode(mac.finalize().into_bytes())
}

/// Токен для нового или перевыпущенного приглашения: вычисляемый, если задан секрет.
pub(crate) fn issue_invitation_token(campaign_id: &str, slot: i16, epoch: i32) -> String {
    match link_secret() {
        Some(secret) => derive_invitation_token(secret, campaign_id, slot, epoch),
        None => random_secret(),
    }
}


#[cfg(test)]
mod tests {
    use super::{derive_invitation_token, digest, normalize_link_secret, random_secret};

    #[test]
    fn link_secret_requires_at_least_32_trimmed_characters() {
        assert_eq!(normalize_link_secret(None), None);
        assert_eq!(normalize_link_secret(Some(" too short ".into())), None);
        assert_eq!(
            normalize_link_secret(Some(format!("  {}  ", "s".repeat(32)))),
            Some("s".repeat(32))
        );
    }

    #[test]
    fn invitation_token_is_deterministic_and_scoped_to_campaign_slot_and_epoch() {
        let secret = "a stable test secret with at least 32 characters";
        let token = derive_invitation_token(secret, "campaign-a", 7, 0);

        assert_eq!(token, derive_invitation_token(secret, "campaign-a", 7, 0));
        assert_eq!(token.len(), 64);
        assert!(token.bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert_ne!(token, derive_invitation_token(secret, "campaign-b", 7, 0));
        assert_ne!(token, derive_invitation_token(secret, "campaign-a", 8, 0));
        assert_ne!(token, derive_invitation_token(secret, "campaign-a", 7, 1));
    }

    #[test]
    fn invitation_token_is_bound_to_the_secret() {
        assert_ne!(
            derive_invitation_token("first secret", "campaign", 1, 0),
            derive_invitation_token("second secret", "campaign", 1, 0)
        );
    }

    #[test]
    fn sha256_digest_matches_the_standard_known_vector() {
        assert_eq!(
            digest("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn random_invitation_secret_is_256_bits_encoded_as_hex() {
        let secret = random_secret();
        assert_eq!(secret.len(), 64);
        assert!(secret.bytes().all(|byte| byte.is_ascii_hexdigit()));
    }
}
