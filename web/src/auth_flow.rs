//! Pure decisions for authentication transitions.

use crate::api::ApiError;
use crate::state::Session;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ExchangeOutcome {
    Install,
    KeepPrevious,
    Reconcile,
    Restore,
}

/// Decide how to finish an invitation exchange without performing I/O or mutating state.
pub(crate) fn exchange_outcome<T>(
    previous: Option<&Session>,
    reconcile: bool,
    result: &Result<T, ApiError>,
) -> ExchangeOutcome {
    if reconcile || (previous.is_some() && matches!(result, Err(error) if error.is_ambiguous())) {
        return ExchangeOutcome::Reconcile;
    }

    match (result.is_ok(), previous.is_some()) {
        (true, _) => ExchangeOutcome::Install,
        (false, true) => ExchangeOutcome::KeepPrevious,
        (false, false) => ExchangeOutcome::Restore,
    }
}

#[cfg(test)]
mod tests {
    use super::{exchange_outcome, ExchangeOutcome};
    use crate::api::ApiError;
    use crate::prelude::User;
    use crate::state::{Auth, Session};
    use congratis_api_types::auth::Role;
    use std::rc::Rc;

    fn user(subject_id: &str) -> User {
        User {
            subject_id: subject_id.into(),
            role: Role::Participant,
            csrf_token: format!("csrf-{subject_id}"),
        }
    }

    #[test]
    fn auth_transition_identity_is_explicit_and_exhaustive() {
        let session = Rc::new(Session::new(user("one")));
        let same_session = Auth::Authenticated(session.clone());
        let another_session = Auth::Authenticated(Rc::new(Session::new(user("one"))));

        assert!(Auth::Anonymous.is_same_transition(&Auth::Anonymous));
        assert!(Auth::Restoring.is_same_transition(&Auth::Restoring));
        assert!(same_session.is_same_transition(&Auth::Authenticated(session.clone())));
        assert!(!same_session.is_same_transition(&another_session));
        assert!(Auth::Exchanging {
            ticket: 7,
            previous: Some(session.clone()),
            reconcile: false,
        }
        .is_same_transition(&Auth::Exchanging {
            ticket: 7,
            previous: None,
            reconcile: true,
        }));
        assert!(!Auth::Exchanging {
            ticket: 7,
            previous: None,
            reconcile: false,
        }
        .is_same_transition(&Auth::Exchanging {
            ticket: 8,
            previous: None,
            reconcile: false,
        }));
        assert!(!Auth::Anonymous.is_same_transition(&Auth::Restoring));
        assert!(Auth::Exchanging {
            ticket: 1,
            previous: None,
            reconcile: false,
        }
        .is_exchanging());
        assert!(!Auth::Anonymous.is_exchanging());
    }

    #[test]
    fn session_matches_the_complete_user_identity() {
        let session = Session::new(user("participant"));
        assert!(session.matches_user(&user("participant")));
        let mut changed_csrf = user("participant");
        changed_csrf.csrf_token = "rotated".into();
        assert!(!session.matches_user(&changed_csrf));
        assert!(!session.matches_user(&user("other")));
    }

    #[test]
    fn ambiguous_errors_are_centralized_and_exhaustive() {
        assert!(ApiError::Network.is_ambiguous());
        assert!(ApiError::BadResponse.is_ambiguous());
        assert!(ApiError::Server.is_ambiguous());
        assert!(!ApiError::Unauthorized.is_ambiguous());
        assert!(!ApiError::SessionReplaced.is_ambiguous());
        assert!(!ApiError::Conflict.is_ambiguous());
        assert!(!ApiError::Message("validation".into()).is_ambiguous());
    }

    #[test]
    fn exchange_outcome_table_covers_success_errors_and_reconciliation() {
        let previous = Session::new(user("previous"));
        let cases = [
            (None, false, Ok(()), ExchangeOutcome::Install),
            (Some(&previous), false, Ok(()), ExchangeOutcome::Install),
            (
                None,
                false,
                Err(ApiError::Network),
                ExchangeOutcome::Restore,
            ),
            (
                None,
                false,
                Err(ApiError::BadResponse),
                ExchangeOutcome::Restore,
            ),
            (
                Some(&previous),
                false,
                Err(ApiError::Network),
                ExchangeOutcome::Reconcile,
            ),
            (
                Some(&previous),
                false,
                Err(ApiError::BadResponse),
                ExchangeOutcome::Reconcile,
            ),
            (
                Some(&previous),
                false,
                Err(ApiError::Server),
                ExchangeOutcome::Reconcile,
            ),
            (
                Some(&previous),
                false,
                Err(ApiError::Forbidden),
                ExchangeOutcome::KeepPrevious,
            ),
            (None, true, Ok(()), ExchangeOutcome::Reconcile),
            (
                Some(&previous),
                true,
                Err(ApiError::Forbidden),
                ExchangeOutcome::Reconcile,
            ),
        ];

        for (previous, reconcile, result, expected) in cases {
            assert_eq!(exchange_outcome(previous, reconcile, &result), expected);
        }
    }
}
