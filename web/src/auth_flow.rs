//! Pure decisions for authentication transitions.

use crate::api::ApiError;
use crate::prelude::User;
use crate::state::Session;
use std::rc::Rc;

/// A typed decision for the completed invitation POST.
/// The payload makes invalid outcome/result combinations unrepresentable.
pub(crate) enum Resolution {
    Install(User),
    KeepPrevious(Rc<Session>, ApiError),
    Restore(ApiError),
    Reconcile,
}

/// Resolve an invitation POST without I/O or state mutation.
pub(crate) fn resolve(
    previous: Option<&Session>,
    reconcile: bool,
    result: Result<User, ApiError>,
) -> Resolution {
    if reconcile || matches!(&result, Err(error) if previous.is_some() && error.is_ambiguous()) {
        return Resolution::Reconcile;
    }

    match result {
        Ok(user) => Resolution::Install(user),
        Err(error) => match previous {
            Some(session) => Resolution::KeepPrevious(Rc::new(session.clone()), error),
            None => Resolution::Restore(error),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::{resolve, Resolution};
    use crate::api::ApiError;
    use crate::prelude::User;
    use crate::state::Session;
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
    fn successful_exchange_installs_the_returned_user() {
        let user = user("new");
        assert!(matches!(
            resolve(None, false, Ok(user.clone())),
            Resolution::Install(installed) if installed == user
        ));
    }

    #[test]
    fn definitive_failure_preserves_previous_session_with_error() {
        let previous = Session::new(user("previous"));
        assert!(matches!(
            resolve(Some(&previous), false, Err(ApiError::Forbidden)),
            Resolution::KeepPrevious(session, ApiError::Forbidden)
                if session.id == previous.id
        ));
    }

    #[test]
    fn failure_without_previous_session_restores_auth_driver() {
        assert!(matches!(
            resolve(None, false, Err(ApiError::Conflict)),
            Resolution::Restore(ApiError::Conflict)
        ));
    }

    #[test]
    fn ambiguous_failure_with_previous_session_requires_cookie_reconciliation() {
        let previous = Session::new(user("previous"));
        for error in [ApiError::Network, ApiError::BadResponse, ApiError::Server] {
            assert!(matches!(
                resolve(Some(&previous), false, Err(error)),
                Resolution::Reconcile
            ));
        }
    }

    #[test]
    fn explicit_reconcile_takes_precedence_over_post_result() {
        let previous = Session::new(user("previous"));
        assert!(matches!(
            resolve(Some(&previous), true, Err(ApiError::Forbidden)),
            Resolution::Reconcile
        ));
        assert!(matches!(
            resolve(None, true, Ok(user("new"))),
            Resolution::Reconcile
        ));
    }

    #[test]
    fn auth_transition_identity_is_explicit_and_exhaustive() {
        use crate::state::Auth;

        let ticket = Rc::new(());
        let same_ticket = ticket.clone();
        let other_ticket = Rc::new(());
        assert!(Auth::Exchanging {
            ticket: ticket.clone(),
            previous: None,
            reconcile: false,
            reconcile_revision: 0,
        }
        .is_same_transition(&Auth::Exchanging {
            ticket: same_ticket,
            previous: None,
            reconcile: true,
            reconcile_revision: 1,
        }));
        assert!(!Auth::Exchanging {
            ticket: ticket.clone(),
            previous: None,
            reconcile: false,
            reconcile_revision: 0,
        }
        .is_same_transition(&Auth::Exchanging {
            ticket: other_ticket,
            previous: None,
            reconcile: false,
            reconcile_revision: 0,
        }));
        assert!(!Auth::Restoring.is_same_transition(&Auth::Anonymous));
    }

    #[test]
    fn session_identity_is_a_comparable_id_not_a_pointer() {
        use crate::state::Auth;

        let first = Session::new(user("participant"));
        let second = Session::new(user("participant"));
        assert_ne!(first.id, second.id);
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
}
