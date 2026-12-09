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

/// Why the live session is being checked against `/api/me`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProbeCause {
    /// The `EventSource` raised `error`: the transport may be down, the session is unknown.
    TransportError,
    /// The server targeted this session with `session_revoked`. The stream was closed
    /// on purpose, and the cookie may already belong to a replacement session.
    Revoked,
}

/// How the transport is recovered after a probe that could not decide anything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reopen {
    /// The stream was closed deliberately, so nobody else will bring it back.
    Now,
    /// The browser is retrying by itself; step in only if the source ends up `CLOSED`.
    WhenClosed,
}

/// A typed decision for a completed session probe.
pub(crate) enum ProbeTransition {
    /// The cookie still belongs to this session: leave everything as it is.
    Keep,
    /// A targeted revocation found a valid cookie: adopt the session it belongs to.
    Reinstall(User),
    /// `/api/me` confirmed the session is dead: return to sign-in and say why.
    End(ApiError),
    /// The probe itself failed. Say so and recover the transport; never end the session.
    Degraded { error: ApiError, reopen: Reopen },
}

/// Decide what a probe result means, without I/O or state mutation.
pub(crate) fn decide_probe(
    cause: ProbeCause,
    result: Result<Option<User>, ApiError>,
) -> ProbeTransition {
    match (cause, result) {
        (_, Ok(None)) => ProbeTransition::End(ApiError::Unauthorized),
        (_, Err(ApiError::SessionReplaced)) => ProbeTransition::End(ApiError::SessionReplaced),
        (ProbeCause::Revoked, Ok(Some(user))) => ProbeTransition::Reinstall(user),
        (ProbeCause::TransportError, Ok(Some(_))) => ProbeTransition::Keep,
        (ProbeCause::Revoked, Err(error)) => ProbeTransition::Degraded {
            error,
            reopen: Reopen::Now,
        },
        (ProbeCause::TransportError, Err(error)) => ProbeTransition::Degraded {
            error,
            reopen: Reopen::WhenClosed,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::{decide_probe, resolve, ProbeCause, ProbeTransition, Reopen, Resolution};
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

    #[test]
    fn a_confirmed_dead_session_ends_whatever_the_cause() {
        for cause in [ProbeCause::TransportError, ProbeCause::Revoked] {
            assert!(matches!(
                decide_probe(cause, Ok(None)),
                ProbeTransition::End(ApiError::Unauthorized)
            ));
            assert!(matches!(
                decide_probe(cause, Err(ApiError::SessionReplaced)),
                ProbeTransition::End(ApiError::SessionReplaced)
            ));
        }
    }

    #[test]
    fn a_valid_cookie_after_a_transport_error_keeps_the_session() {
        assert!(matches!(
            decide_probe(ProbeCause::TransportError, Ok(Some(user("same")))),
            ProbeTransition::Keep
        ));
    }

    #[test]
    fn a_valid_cookie_after_a_targeted_revocation_reinstalls_the_session() {
        let replacement = user("replacement");
        assert!(matches!(
            decide_probe(ProbeCause::Revoked, Ok(Some(replacement.clone()))),
            ProbeTransition::Reinstall(installed) if installed == replacement
        ));
    }

    #[test]
    fn an_inconclusive_probe_never_ends_the_session() {
        for error in [
            ApiError::Network,
            ApiError::Server,
            ApiError::BadResponse,
            ApiError::Forbidden,
            ApiError::RateLimited,
        ] {
            for cause in [ProbeCause::TransportError, ProbeCause::Revoked] {
                assert!(matches!(
                    decide_probe(cause, Err(error.clone())),
                    ProbeTransition::Degraded { .. }
                ));
            }
        }
    }

    #[test]
    fn a_deliberately_closed_stream_reopens_at_once_and_a_retrying_one_waits() {
        assert!(matches!(
            decide_probe(ProbeCause::Revoked, Err(ApiError::Network)),
            ProbeTransition::Degraded {
                error: ApiError::Network,
                reopen: Reopen::Now
            }
        ));
        assert!(matches!(
            decide_probe(ProbeCause::TransportError, Err(ApiError::Network)),
            ProbeTransition::Degraded {
                error: ApiError::Network,
                reopen: Reopen::WhenClosed
            }
        ));
    }
}
