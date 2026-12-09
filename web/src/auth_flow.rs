//! Pure decisions for authentication transitions.

use crate::api::ApiError;
use crate::prelude::User;
use crate::state::{Auth, Session};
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
///
/// `current` is the session this tab holds. The cookie is shared by every tab of the
/// browser, so a valid cookie after a transport error may already belong to someone else
/// (another tab signed in as a different participant or as the admin): that is a switch
/// of identity, not a reason to keep the old one.
pub(crate) fn decide_probe(
    cause: ProbeCause,
    current: &Session,
    result: Result<Option<User>, ApiError>,
) -> ProbeTransition {
    match (cause, result) {
        (_, Ok(None)) => ProbeTransition::End(ApiError::Unauthorized),
        (_, Err(ApiError::SessionReplaced)) => ProbeTransition::End(ApiError::SessionReplaced),
        (ProbeCause::Revoked, Ok(Some(user))) => ProbeTransition::Reinstall(user),
        (ProbeCause::TransportError, Ok(Some(user))) if current.matches_user(&user) => {
            ProbeTransition::Keep
        }
        (ProbeCause::TransportError, Ok(Some(user))) => ProbeTransition::Reinstall(user),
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

/// What the browser's cookie says about the identity this tab shows.
///
/// One browser has one cookie, hence one active identity, whatever tabs are open. A tab
/// learns the current identity only from `/api/me`; this is the decision for its answer.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum CookieSync {
    /// The cookie still belongs to the identity the tab shows: nothing to rebuild.
    /// A tab that shows nobody and finds no session gets `SignedOut`, which the effect
    /// layer applies idempotently.
    Unchanged,
    /// The cookie belongs to a different identity (or to one the tab did not have):
    /// drop what the old identity owned and show the new one.
    Switch(User),
    /// The cookie holds no session any more.
    SignedOut,
    /// The server says the session was replaced.
    Ended(ApiError),
    /// The check itself failed. Nothing was learned, so nothing changes.
    Failed(ApiError),
}

/// Decide what a cookie check means for the tab, without I/O or state mutation.
/// `previous` is the session the tab shows, if any.
pub(crate) fn decide_cookie_sync(
    previous: Option<&Session>,
    result: Result<Option<User>, ApiError>,
) -> CookieSync {
    match result {
        Ok(Some(user)) if previous.is_some_and(|session| session.matches_user(&user)) => {
            CookieSync::Unchanged
        }
        Ok(Some(user)) => CookieSync::Switch(user),
        Ok(None) => CookieSync::SignedOut,
        Err(ApiError::SessionReplaced) => CookieSync::Ended(ApiError::SessionReplaced),
        Err(error) => CookieSync::Failed(error),
    }
}

/// Did an `/api/me` answer tell anything about the cookie? A failed check learned
/// nothing, so it must not shut out an older read that did.
pub(crate) fn tells_about_cookie(result: &Result<Option<User>, ApiError>) -> bool {
    matches!(result, Ok(_) | Err(ApiError::SessionReplaced))
}

/// The order of `/api/me` reads as a plain value. Several sources read the cookie
/// independently (another tab's message, an own POST, logout, the SSE probe, restore on
/// load) and `map_future` orders reads only inside one pipeline. A read begun later is
/// fresher; an answer is never applied after a fresher one. Every transition is a pure
/// function from the old value to the new one; the single cell that holds the value is
/// `state::CookieReads`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ReadOrder {
    started: u64,
    applied: u64,
}

impl ReadOrder {
    /// A read is sent: its ticket and the order that includes it.
    pub(crate) fn begin(self) -> (Self, u64) {
        let ticket = self.started + 1;
        (
            Self {
                started: ticket,
                ..self
            },
            ticket,
        )
    }

    /// An answer for `ticket` arrives: may it be applied, and the order after it. A read
    /// overtaken by a fresher applied one is rejected and changes nothing. A read that
    /// is not `informative` is admitted without outranking older ones.
    pub(crate) fn admit(self, ticket: u64, informative: bool) -> (Self, bool) {
        if ticket < self.applied {
            return (self, false);
        }
        let next = if informative {
            Self {
                applied: ticket,
                ..self
            }
        } else {
            self
        };
        (next, true)
    }

    /// This tab changed the cookie itself: every read begun before this moment may have
    /// been served with the old cookie. The mark takes a ticket of its own, so a read
    /// begun right before it is strictly older.
    pub(crate) fn supersede(self) -> Self {
        let (marked, ticket) = self.begin();
        Self {
            applied: ticket,
            ..marked
        }
    }
}

/// What to do with the answer of one cookie read.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum CookieRead {
    /// A sign-in of this tab is in flight and owns `Auth`; it reconciles when it ends.
    DeferToExchange,
    /// A fresher read has been applied already.
    Stale,
    /// Apply `sync`; `had_session` says whether the tab showed an identity.
    Apply { had_session: bool, sync: CookieSync },
}

/// Judge the answer of read `ticket` against the `Auth` the tab has *now* (a newer read
/// must be able to correct what an older one has already changed, so the `Auth` of the
/// moment the question was asked is deliberately not compared). Returns the order after
/// the answer. No I/O, no state mutation.
pub(crate) fn judge_cookie_read(
    current: &Auth,
    order: ReadOrder,
    ticket: u64,
    result: Result<Option<User>, ApiError>,
) -> (ReadOrder, CookieRead) {
    if current.is_exchanging() {
        return (order, CookieRead::DeferToExchange);
    }
    let (order, admitted) = order.admit(ticket, tells_about_cookie(&result));
    if !admitted {
        return (order, CookieRead::Stale);
    }
    let previous = current.session();
    let had_session = previous.is_some();
    let sync = decide_cookie_sync(previous.as_deref(), result);
    (order, CookieRead::Apply { had_session, sync })
}

/// Whether a finished sign-in POST (invitation exchange, admin login) may have replaced
/// the browser's cookie, so that the other tabs must look again. A failure the request
/// may have survived (timeout, dropped connection) counts: `Set-Cookie` may have applied.
pub(crate) fn sign_in_may_have_changed_cookie<T>(result: &Result<T, ApiError>) -> bool {
    match result {
        Ok(_) => true,
        Err(error) => error.is_ambiguous(),
    }
}

/// A 401 from logout means the server-side session is already absent.
pub(crate) fn logout_unauthorized_is_complete(error: &ApiError) -> bool {
    matches!(
        error,
        ApiError::Unauthorized | ApiError::UnauthorizedMessage(_)
    )
}

/// Whether a finished logout left the browser without a session: it succeeded, or the
/// server did not recognise the cookie in the first place.
pub(crate) fn logout_cleared_cookie(result: &Result<(), ApiError>) -> bool {
    match result {
        Ok(()) => true,
        Err(error) => logout_unauthorized_is_complete(error),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        decide_cookie_sync, decide_probe, judge_cookie_read, logout_cleared_cookie, resolve,
        sign_in_may_have_changed_cookie, tells_about_cookie, CookieRead, CookieSync, ProbeCause,
        ProbeTransition, ReadOrder, Reopen, Resolution,
    };
    use crate::api::ApiError;
    use crate::prelude::User;
    use crate::state::Auth;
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

    fn held(subject_id: &str) -> Session {
        Session::new(user(subject_id))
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
                decide_probe(cause, &held("same"), Ok(None)),
                ProbeTransition::End(ApiError::Unauthorized)
            ));
            assert!(matches!(
                decide_probe(cause, &held("same"), Err(ApiError::SessionReplaced)),
                ProbeTransition::End(ApiError::SessionReplaced)
            ));
        }
    }

    #[test]
    fn a_valid_cookie_after_a_transport_error_keeps_the_session() {
        assert!(matches!(
            decide_probe(
                ProbeCause::TransportError,
                &held("same"),
                Ok(Some(user("same")))
            ),
            ProbeTransition::Keep
        ));
    }

    #[test]
    fn a_valid_cookie_after_a_targeted_revocation_reinstalls_the_session() {
        let replacement = user("replacement");
        assert!(matches!(
            decide_probe(
                ProbeCause::Revoked,
                &held("old"),
                Ok(Some(replacement.clone()))
            ),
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
                    decide_probe(cause, &held("same"), Err(error.clone())),
                    ProbeTransition::Degraded { .. }
                ));
            }
        }
    }

    #[test]
    fn a_deliberately_closed_stream_reopens_at_once_and_a_retrying_one_waits() {
        assert!(matches!(
            decide_probe(ProbeCause::Revoked, &held("same"), Err(ApiError::Network)),
            ProbeTransition::Degraded {
                error: ApiError::Network,
                reopen: Reopen::Now
            }
        ));
        assert!(matches!(
            decide_probe(
                ProbeCause::TransportError,
                &held("same"),
                Err(ApiError::Network)
            ),
            ProbeTransition::Degraded {
                error: ApiError::Network,
                reopen: Reopen::WhenClosed
            }
        ));
    }

    #[test]
    fn a_valid_cookie_of_another_identity_after_a_transport_error_is_a_switch() {
        // Another tab signed in as someone else while this tab's stream was down.
        let other = user("other");
        assert!(matches!(
            decide_probe(
                ProbeCause::TransportError,
                &held("same"),
                Ok(Some(other.clone()))
            ),
            ProbeTransition::Reinstall(installed) if installed == other
        ));
    }

    #[test]
    fn the_same_subject_with_a_rotated_session_is_still_a_switch() {
        let mut rotated = user("same");
        rotated.csrf_token = "rotated".into();
        assert!(matches!(
            decide_probe(ProbeCause::TransportError, &held("same"), Ok(Some(rotated))),
            ProbeTransition::Reinstall(_)
        ));
    }

    #[test]
    fn a_cookie_of_the_same_identity_changes_nothing() {
        let shown = held("participant");
        assert_eq!(
            decide_cookie_sync(Some(&shown), Ok(Some(user("participant")))),
            CookieSync::Unchanged
        );
    }

    #[test]
    fn a_cookie_of_another_identity_is_a_switch_for_every_kind_of_tab() {
        let other = user("other");
        // Participant A -> participant B.
        assert_eq!(
            decide_cookie_sync(Some(&held("a")), Ok(Some(other.clone()))),
            CookieSync::Switch(other.clone())
        );
        // A tab that showed nobody (landing, invitation screen) adopts the identity.
        assert_eq!(
            decide_cookie_sync(None, Ok(Some(other.clone()))),
            CookieSync::Switch(other)
        );
    }

    #[test]
    fn a_role_change_is_a_switch() {
        let admin = User {
            subject_id: "a".into(),
            role: Role::Admin,
            csrf_token: "csrf-a".into(),
        };
        assert_eq!(
            decide_cookie_sync(Some(&held("a")), Ok(Some(admin.clone()))),
            CookieSync::Switch(admin)
        );
    }

    #[test]
    fn an_empty_cookie_signs_the_tab_out_with_or_without_a_session() {
        assert_eq!(
            decide_cookie_sync(Some(&held("a")), Ok(None)),
            CookieSync::SignedOut
        );
        assert_eq!(decide_cookie_sync(None, Ok(None)), CookieSync::SignedOut);
    }

    #[test]
    fn a_replaced_session_ends_and_a_failed_check_decides_nothing() {
        assert_eq!(
            decide_cookie_sync(Some(&held("a")), Err(ApiError::SessionReplaced)),
            CookieSync::Ended(ApiError::SessionReplaced)
        );
        for error in [ApiError::Network, ApiError::Timeout, ApiError::Server] {
            assert_eq!(
                decide_cookie_sync(Some(&held("a")), Err(error.clone())),
                CookieSync::Failed(error)
            );
        }
    }

    #[test]
    fn a_sign_in_that_may_have_set_the_cookie_is_announced_to_other_tabs() {
        assert!(sign_in_may_have_changed_cookie(&Ok(user("new"))));
        for error in [ApiError::Network, ApiError::Timeout, ApiError::Server] {
            assert!(sign_in_may_have_changed_cookie::<User>(&Err(error)));
        }
    }

    #[test]
    fn a_refused_sign_in_leaves_the_cookie_and_the_other_tabs_alone() {
        for error in [
            ApiError::Forbidden,
            ApiError::Conflict,
            ApiError::Unauthorized,
            ApiError::RateLimited,
            ApiError::Message("validation".into()),
        ] {
            assert!(!sign_in_may_have_changed_cookie::<User>(&Err(error)));
        }
    }

    #[test]
    fn a_logout_clears_the_cookie_when_it_succeeded_or_found_none() {
        assert!(logout_cleared_cookie(&Ok(())));
        assert!(logout_cleared_cookie(&Err(ApiError::Unauthorized)));
        assert!(logout_cleared_cookie(&Err(ApiError::UnauthorizedMessage(
            "Сессия истекла".into()
        ))));
        assert!(!logout_cleared_cookie(&Err(ApiError::Network)));
        assert!(!logout_cleared_cookie(&Err(ApiError::SessionReplaced)));
    }
    // --- the order of /api/me reads is a pure value -------------------------------------

    #[test]
    fn tickets_grow_with_every_begun_read_and_begin_changes_nothing_else() {
        let (order, first) = ReadOrder::default().begin();
        let (order, second) = order.begin();
        assert!(first < second);
        // Beginning a read applies nothing: the first answer is still admitted.
        assert!(order.admit(first, true).1);
    }

    #[test]
    fn an_informative_answer_outranks_older_reads_but_not_itself() {
        let (order, older) = ReadOrder::default().begin();
        let (order, newer) = order.begin();
        let (order, admitted) = order.admit(newer, true);
        assert!(admitted);
        assert!(!order.admit(older, true).1, "older than an applied read");
        assert!(
            order.admit(newer, true).1,
            "the applied read itself is fine"
        );
    }

    #[test]
    fn a_rejected_answer_leaves_the_order_untouched() {
        let (order, older) = ReadOrder::default().begin();
        let (order, newer) = order.begin();
        let (order, _) = order.admit(newer, true);
        let (after, admitted) = order.admit(older, true);
        assert!(!admitted);
        assert_eq!(after, order);
    }

    #[test]
    fn an_uninformative_answer_is_admitted_without_outranking_anyone() {
        let (order, older) = ReadOrder::default().begin();
        let (order, newer) = order.begin();
        let (order, admitted) = order.admit(newer, false);
        assert!(admitted);
        assert!(order.admit(older, true).1);
    }

    #[test]
    fn superseding_invalidates_every_read_begun_before_it_and_only_those() {
        let (order, before) = ReadOrder::default().begin();
        let order = order.supersede();
        let (order, after) = order.begin();
        assert!(!order.admit(before, true).1);
        assert!(order.admit(after, true).1);
    }

    #[test]
    fn transitions_are_pure_values_not_hidden_state() {
        let start = ReadOrder::default();
        assert_eq!(start.begin(), start.begin());
        assert_eq!(start.supersede(), start.supersede());
    }

    #[test]
    fn only_answers_that_say_something_about_the_cookie_are_informative() {
        assert!(tells_about_cookie(&Ok(None)));
        assert!(tells_about_cookie(&Ok(Some(user("a")))));
        assert!(tells_about_cookie(&Err(ApiError::SessionReplaced)));
        assert!(!tells_about_cookie(&Err(ApiError::Network)));
        assert!(!tells_about_cookie(&Err(ApiError::Server)));
    }

    #[test]
    fn a_read_is_judged_against_the_auth_the_tab_has_now() {
        let (order, ticket) = ReadOrder::default().begin();
        let shown = Auth::Authenticated(Rc::new(held("a")));
        let (_, verdict) = judge_cookie_read(&shown, order, ticket, Ok(Some(user("b"))));
        assert_eq!(
            verdict,
            CookieRead::Apply {
                had_session: true,
                sync: CookieSync::Switch(user("b")),
            }
        );
        let (_, verdict) = judge_cookie_read(&Auth::Anonymous, order, ticket, Ok(None));
        assert_eq!(
            verdict,
            CookieRead::Apply {
                had_session: false,
                sync: CookieSync::SignedOut,
            }
        );
    }

    #[test]
    fn a_stale_read_is_dropped_and_the_order_is_unchanged() {
        let (order, older) = ReadOrder::default().begin();
        let (order, newer) = order.begin();
        let (order, _) = judge_cookie_read(&Auth::Anonymous, order, newer, Ok(None));
        let (after, verdict) =
            judge_cookie_read(&Auth::Anonymous, order, older, Ok(Some(user("gone"))));
        assert_eq!(verdict, CookieRead::Stale);
        assert_eq!(after, order);
    }

    #[test]
    fn an_answer_during_an_own_exchange_is_deferred_and_does_not_move_the_order() {
        let (order, ticket) = ReadOrder::default().begin();
        let exchanging = Auth::Exchanging {
            ticket: Rc::new(()),
            previous: None,
            reconcile: false,
            reconcile_revision: 0,
        };
        let (after, verdict) = judge_cookie_read(&exchanging, order, ticket, Ok(None));
        assert_eq!(verdict, CookieRead::DeferToExchange);
        assert_eq!(after, order);
    }
}
