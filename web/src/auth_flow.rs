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
    fn user(subject_id: &str) -> User {
        User {
            subject_id: subject_id.into(),
            role: Role::Participant,
            csrf_token: format!("csrf-{subject_id}"),
        }
    }

    #[test]
    fn auth_transition_identity_is_explicit_and_exhaustive() {
        use std::rc::Rc;

        let ticket = Rc::new(());
        let same_ticket = ticket.clone();
        let other_ticket = Rc::new(());
        assert!(Auth::Exchanging {
            ticket: ticket.clone(),
            previous: None,
            reconcile: false,
        }
        .is_same_transition(&Auth::Exchanging {
            ticket: same_ticket,
            previous: None,
            reconcile: true,
        }));
        assert!(!Auth::Exchanging {
            ticket: ticket.clone(),
            previous: None,
            reconcile: false,
        }
        .is_same_transition(&Auth::Exchanging {
            ticket: other_ticket,
            previous: None,
            reconcile: false,
        }));
        assert!(!Auth::Restoring.is_same_transition(&Auth::Anonymous));
    }

    #[test]
    fn session_identity_is_a_comparable_id_not_a_pointer() {
        use std::rc::Rc;

        let first = Session::new(user("participant"));
        let second = Session::new(user("participant"));
        assert_ne!(first.id, second.id);
        // Клон разделяет идентичность и состояние завершения.
        assert_eq!(first.clone().id, first.id);
        let a = Auth::Authenticated(Rc::new(first.clone()));
        let b = Auth::Authenticated(Rc::new(first));
        let c = Auth::Authenticated(Rc::new(second));
        assert!(a.is_same_transition(&b));
        assert!(!a.is_same_transition(&c));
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
