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
pub(crate) fn link_secret() -> Option<&'static str> {
    static SECRET: OnceLock<Option<String>> = OnceLock::new();
    SECRET
        .get_or_init(|| {
            std::env::var("INVITATION_LINK_SECRET")
                .ok()
                .map(|value| value.trim().to_owned())
                .filter(|value| value.len() >= MIN_LINK_SECRET_LEN)
        })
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
