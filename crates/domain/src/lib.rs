//! Framework-independent Congratis business rules.

pub const MIN_CAMPAIGN_PARTICIPANTS: i16 = 1;
pub const MAX_CAMPAIGN_PARTICIPANTS: i16 = 35;
pub const SECRET_HEX_LENGTH: usize = 64;
pub const LEGACY_CAMPAIGN_ID: &str = "legacy-default";
pub const MIN_GREETINGS_FOR_VOTING: usize = 3;
pub const MAX_VOTING_LIKES: usize = 5;

/// Voting budget excludes the participant's own greeting and is capped globally.
pub const fn voting_like_limit(greeting_count: usize) -> usize {
    let available = greeting_count.saturating_sub(1);
    if available < MAX_VOTING_LIKES {
        available
    } else {
        MAX_VOTING_LIKES
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValidationError {
    InvalidCampaignSize,
    InvalidSecret,
    LegacyCampaignCannotBeDeleted,
    CampaignNameConfirmationMismatch,
}

pub fn validate_campaign_size(count: i16) -> Result<(), ValidationError> {
    if (MIN_CAMPAIGN_PARTICIPANTS..=MAX_CAMPAIGN_PARTICIPANTS).contains(&count) {
        Ok(())
    } else {
        Err(ValidationError::InvalidCampaignSize)
    }
}

pub fn is_valid_secret(value: &str) -> bool {
    value.len() == SECRET_HEX_LENGTH && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub fn validate_campaign_deletion(
    campaign_id: &str,
    campaign_name: &str,
    confirmation: &str,
) -> Result<(), ValidationError> {
    if campaign_id == LEGACY_CAMPAIGN_ID {
        return Err(ValidationError::LegacyCampaignCannotBeDeleted);
    }
    if campaign_name != confirmation {
        return Err(ValidationError::CampaignNameConfirmationMismatch);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn campaign_size_accepts_only_one_through_thirty_five() {
        for count in MIN_CAMPAIGN_PARTICIPANTS..=MAX_CAMPAIGN_PARTICIPANTS {
            assert_eq!(validate_campaign_size(count), Ok(()));
        }
        assert_eq!(
            validate_campaign_size(0),
            Err(ValidationError::InvalidCampaignSize)
        );
        assert_eq!(
            validate_campaign_size(36),
            Err(ValidationError::InvalidCampaignSize)
        );
    }

    #[test]
    fn voting_like_budget_excludes_own_greeting_and_caps_at_five() {
        assert_eq!(voting_like_limit(0), 0);
        assert_eq!(voting_like_limit(1), 0);
        assert_eq!(voting_like_limit(2), 1);
        assert_eq!(voting_like_limit(6), 5);
        assert_eq!(voting_like_limit(20), 5);
        assert_eq!(MIN_GREETINGS_FOR_VOTING, 3);
    }

    #[test]
    fn secret_requires_exactly_64_hexadecimal_characters() {
        assert!(is_valid_secret(&"a".repeat(SECRET_HEX_LENGTH)));
        assert!(is_valid_secret(&"A1".repeat(SECRET_HEX_LENGTH / 2)));
        assert!(!is_valid_secret(&"a".repeat(SECRET_HEX_LENGTH - 1)));
        assert!(!is_valid_secret(&"g".repeat(SECRET_HEX_LENGTH)));
    }

    #[test]
    fn legacy_campaign_cannot_be_deleted() {
        assert_eq!(
            validate_campaign_deletion(LEGACY_CAMPAIGN_ID, "legacy", "legacy"),
            Err(ValidationError::LegacyCampaignCannotBeDeleted)
        );
    }

    #[test]
    fn campaign_deletion_requires_exact_name_confirmation() {
        assert_eq!(
            validate_campaign_deletion("campaign-1", "New Year", "new year"),
            Err(ValidationError::CampaignNameConfirmationMismatch)
        );
        assert_eq!(
            validate_campaign_deletion("campaign-1", "New Year", "New Year"),
            Ok(())
        );
    }
}
