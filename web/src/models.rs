//! DTO ответов API.

// Общие DTO живут в `congratis-api-types`: один источник истины для сервера и браузера.
use crate::ids::{CardPos, GreetingSlot, RosterSlot};
use crate::prelude::*;
pub(crate) use congratis_api_types::campaigns::{
    CampaignAdminItem, CampaignSummary, CreateCampaignResponse,
};
pub(crate) use congratis_api_types::greetings::LikeResponse;
pub(crate) use congratis_api_types::invitations::{
    CampaignLinks, CreatedInvitation, InvitationLinkItem,
};
pub(crate) use congratis_api_types::leaderboard::LeaderboardEntry;
pub(crate) use congratis_api_types::participants::Participant;
use futures_signals::signal::Signal;

#[derive(Clone)]
pub(crate) struct InvitationLink {
    pub(crate) ornament_number: i16,
    pub(crate) url: String,
}

/// Однопроходная сводка по участникам кампании.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct CampaignStats {
    pub(crate) greetings: usize,
    pub(crate) photos: usize,
    pub(crate) likes: usize,
    pub(crate) activated: usize,
}

/// Live aggregate over participant row state, including in-place row mutations.
pub(crate) fn campaign_stats_signal(
    participants: &MutableVec<ParticipantItemState>,
) -> impl futures_signals::signal::Signal<Item = CampaignStats> + 'static {
    participants
        .signal_vec_cloned()
        .map_signal(|participant| {
            let submitted = participant.submitted.clone();
            let avatar = participant.avatar_filename.clone();
            let likes = participant.like_count.clone();
            let activated = participant.activated.clone();
            map_ref! {
                let submitted = submitted.signal(),
                let avatar = avatar.signal_cloned(),
                let likes = likes.signal(),
                let activated = activated.signal() =>
                    (
                        *submitted as usize,
                        avatar.is_some() as usize,
                        *likes,
                        *activated as usize,
                    )
            }
        })
        .to_signal_cloned()
        .map(|items| {
            items
                .iter()
                .fold(CampaignStats::default(), |mut stats, item| {
                    stats.greetings += item.0;
                    stats.photos += item.1;
                    stats.likes += item.2;
                    stats.activated += item.3;
                    stats
                })
        })
}

impl From<&[Participant]> for CampaignStats {
    fn from(participants: &[Participant]) -> Self {
        participants
            .iter()
            .fold(Self::default(), |mut stats, participant| {
                stats.greetings += participant.submitted as usize;
                stats.photos += participant.avatar_filename.is_some() as usize;
                stats.likes += participant.like_count;
                stats.activated += participant.activated as usize;
                stats
            })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PhaseNoticeKind {
    Success,
    Warning,
    Error,
}

/// Сообщение о переходе фазы, принадлежащее стабильной строке кампании.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PhaseNotice {
    pub(crate) kind: PhaseNoticeKind,
    pub(crate) text: String,
}

/// Reactive campaign row. Identity is stable across server refreshes; fields update in place.
#[derive(Clone)]
pub(crate) struct CampaignItemState {
    pub(crate) id: String,
    pub(crate) name: Mutable<String>,
    pub(crate) phase: Mutable<congratis_api_types::campaigns::CampaignPhase>,
    pub(crate) participant_count: Mutable<usize>,
    pub(crate) submitted_count: Mutable<usize>,
    pub(crate) phase_notice: Mutable<Option<PhaseNotice>>,
}

impl CampaignItemState {
    pub(crate) fn new(item: &CampaignAdminItem) -> Self {
        Self {
            id: item.id.clone(),
            name: Mutable::new(item.name.clone()),
            phase: Mutable::new(item.phase),
            participant_count: Mutable::new(item.participant_count),
            submitted_count: Mutable::new(item.submitted_count),
            phase_notice: Mutable::new(None),
        }
    }

    pub(crate) fn update_from(&self, item: &CampaignAdminItem) {
        self.name.set_neq(item.name.clone());
        self.phase.set_neq(item.phase);
        self.participant_count.set_neq(item.participant_count);
        self.submitted_count.set_neq(item.submitted_count);
        // Online presence is owned by AdminPresence and must not be overwritten
        // by a potentially stale campaign snapshot.
    }
}

/// Reactive participant row. Presence and greeting metadata have independent signals.
#[derive(Clone)]
pub(crate) struct ParticipantItemState {
    pub(crate) ornament_number: i16,
    pub(crate) activated: Mutable<bool>,
    pub(crate) submitted: Mutable<bool>,
    pub(crate) revoked: Mutable<bool>,
    pub(crate) online: Mutable<bool>,
    pub(crate) filling: Mutable<bool>,
    pub(crate) display_name: Mutable<Option<String>>,
    pub(crate) surname: Mutable<Option<String>>,
    pub(crate) first_name: Mutable<Option<String>>,
    pub(crate) avatar_filename: Mutable<Option<String>>,
    pub(crate) created_at: Mutable<i64>,
    pub(crate) used_at: Mutable<Option<i64>>,
    pub(crate) like_count: Mutable<usize>,
}

impl ParticipantItemState {
    pub(crate) fn new(item: &Participant) -> Self {
        Self {
            ornament_number: item.ornament_number,
            activated: Mutable::new(item.activated),
            submitted: Mutable::new(item.submitted),
            revoked: Mutable::new(item.revoked),
            online: Mutable::new(item.online),
            filling: Mutable::new(item.filling),
            display_name: Mutable::new(item.display_name.clone()),
            surname: Mutable::new(item.surname.clone()),
            first_name: Mutable::new(item.first_name.clone()),
            avatar_filename: Mutable::new(item.avatar_filename.clone()),
            created_at: Mutable::new(item.created_at),
            used_at: Mutable::new(item.used_at),
            like_count: Mutable::new(item.like_count),
        }
    }

    pub(crate) fn update_from(&self, item: &Participant) {
        self.activated.set_neq(item.activated);
        self.submitted.set_neq(item.submitted);
        self.revoked.set_neq(item.revoked);
        self.online.set_neq(item.online);
        self.filling.set_neq(item.filling);
        self.display_name.set_neq(item.display_name.clone());
        self.surname.set_neq(item.surname.clone());
        self.first_name.set_neq(item.first_name.clone());
        self.avatar_filename.set_neq(item.avatar_filename.clone());
        self.created_at.set_neq(item.created_at);
        self.used_at.set_neq(item.used_at);
        self.like_count.set_neq(item.like_count);
    }
}

/// Reactive greeting row. Like and text changes no longer replace the greeting collection.
#[derive(Clone)]
pub(crate) struct GreetingItemState {
    pub(crate) id: String,
    /// Что значит число с сервера, определяет фаза: слот участника или позиция карточки.
    slot: Mutable<GreetingSlot>,
    pub(crate) display_name: Mutable<String>,
    pub(crate) surname: Mutable<String>,
    pub(crate) first_name: Mutable<String>,
    pub(crate) avatar_url: Mutable<Option<String>>,
    pub(crate) message: Mutable<String>,
    pub(crate) like_count: Mutable<usize>,
    pub(crate) like_pending: Mutable<bool>,
    pub(crate) like_celebration: Mutable<bool>,
    pub(crate) liked_by_me: Mutable<bool>,
    pub(crate) is_mine: Mutable<bool>,
    pub(crate) can_like: Mutable<bool>,
}

impl GreetingItemState {
    /// `phase` нужна, чтобы дать числу с сервера тип: в Voting это синтетическая
    /// позиция карточки, в Writing и Presentation — слот участника.
    pub(crate) fn new(
        item: &congratis_api_types::greetings::Greeting,
        phase: congratis_api_types::campaigns::CampaignPhase,
    ) -> Self {
        Self {
            id: item.id.clone(),
            slot: Mutable::new(slot_for(phase, item.ornament_number)),
            display_name: Mutable::new(item.display_name.clone()),
            surname: Mutable::new(item.surname.clone()),
            first_name: Mutable::new(item.first_name.clone()),
            avatar_url: Mutable::new(item.avatar_url.clone()),
            message: Mutable::new(item.message.clone()),
            like_count: Mutable::new(item.like_count),
            like_pending: Mutable::new(false),
            like_celebration: Mutable::new(false),
            liked_by_me: Mutable::new(item.liked_by_me),
            is_mine: Mutable::new(item.is_mine),
            can_like: Mutable::new(item.can_like),
        }
    }

    /// Ключ поздравления. Строка переживает смену фазы (сопоставление по `id`),
    /// поэтому смысл номера обновляется вместе с остальными полями.
    pub(crate) fn slot(&self) -> GreetingSlot {
        self.slot.get()
    }

    /// Тот же ключ как сигнал: нужен там, где таблицу «шар -> поздравление» строят реактивно.
    pub(crate) fn slot_signal(&self) -> impl futures_signals::signal::Signal<Item = GreetingSlot> {
        self.slot.signal()
    }

    pub(crate) fn update_from(
        &self,
        item: &congratis_api_types::greetings::Greeting,
        phase: congratis_api_types::campaigns::CampaignPhase,
    ) {
        self.slot.set_neq(slot_for(phase, item.ornament_number));
        self.display_name.set_neq(item.display_name.clone());
        self.surname.set_neq(item.surname.clone());
        self.first_name.set_neq(item.first_name.clone());
        self.avatar_url.set_neq(item.avatar_url.clone());
        self.message.set_neq(item.message.clone());
        self.like_count.set_neq(item.like_count);
        self.liked_by_me.set_neq(item.liked_by_me);
        self.is_mine.set_neq(item.is_mine);
        self.can_like.set_neq(item.can_like);
    }

    /// Слот участника; `None` для карточек Voting.
    pub(crate) fn roster_slot(&self) -> Option<RosterSlot> {
        self.slot().roster()
    }

    pub(crate) fn to_api(&self) -> congratis_api_types::greetings::Greeting {
        congratis_api_types::greetings::Greeting {
            id: self.id.clone(),
            ornament_number: self.slot().wire(),
            display_name: self.display_name.get_cloned(),
            surname: self.surname.get_cloned(),
            first_name: self.first_name.get_cloned(),
            avatar_url: self.avatar_url.get_cloned(),
            message: self.message.get_cloned(),
            like_count: self.like_count.get(),
            liked_by_me: self.liked_by_me.get(),
            is_mine: self.is_mine.get(),
            can_like: self.can_like.get(),
        }
    }
}

/// Единственное место, где число с сервера получает смысл.
pub(crate) fn slot_for(
    phase: congratis_api_types::campaigns::CampaignPhase,
    number: i16,
) -> GreetingSlot {
    use congratis_api_types::campaigns::CampaignPhase;
    match phase {
        CampaignPhase::Voting => GreetingSlot::Card(CardPos::new(number)),
        CampaignPhase::Writing | CampaignPhase::Presentation => {
            GreetingSlot::Roster(RosterSlot::new(number))
        }
    }
}

/// Собственное поздравление. В Voting номера анонимны, поэтому «своё» определяет
/// только признак `is_mine`; слот участника годится лишь там, где он и есть ключ.
pub(crate) fn own_greeting(
    greetings: &[GreetingItemState],
    own: RosterSlot,
) -> Option<&GreetingItemState> {
    pick_own(greetings, own, |greeting| {
        (greeting.is_mine.get(), greeting.slot())
    })
}

/// Правило «своё»: признак `is_mine`, иначе слот участника.
fn pick_own<T>(
    items: &[T],
    own: RosterSlot,
    facts: impl Fn(&T) -> (bool, GreetingSlot),
) -> Option<&T> {
    items.iter().find(|item| facts(item).0).or_else(|| {
        items
            .iter()
            .find(|item| facts(item).1 == GreetingSlot::Roster(own))
    })
}

/// Слот своего поздравления: следит за составом списка, `is_mine` и слотом каждой строки.
pub(crate) fn own_greeting_slot_signal(
    greetings: &MutableVec<GreetingItemState>,
    own: RosterSlot,
) -> impl Signal<Item = Option<GreetingSlot>> {
    greetings
        .signal_vec_cloned()
        .map_signal(|greeting| {
            map_ref! {
                let mine = greeting.is_mine.signal(),
                let slot = greeting.slot_signal() => (*mine, *slot)
            }
        })
        .to_signal_cloned()
        .map(move |rows| pick_own(&rows, own, |row| *row).map(|&(_, slot)| slot))
}

#[cfg(test)]
pub(crate) fn own_greeting_slot(
    greetings: &[GreetingItemState],
    own: RosterSlot,
) -> Option<GreetingSlot> {
    own_greeting(greetings, own).map(|greeting| greeting.slot())
}

/// Слоты участников в порядке списка — единственное правило этой выборки.
pub(crate) fn roster_of(items: &[GreetingItemState]) -> Vec<RosterSlot> {
    items
        .iter()
        .filter_map(GreetingItemState::roster_slot)
        .collect()
}

#[cfg(test)]
mod greeting_slot_tests {
    use super::*;
    use congratis_api_types::campaigns::CampaignPhase;
    use congratis_api_types::greetings::Greeting;

    fn item(number: i16, mine: bool, phase: CampaignPhase) -> GreetingItemState {
        GreetingItemState::new(
            &Greeting {
                id: format!("g-{number}"),
                ornament_number: number,
                display_name: String::new(),
                surname: String::new(),
                first_name: String::new(),
                avatar_url: None,
                message: String::new(),
                like_count: 0,
                liked_by_me: false,
                is_mine: mine,
                can_like: false,
            },
            phase,
        )
    }

    #[test]
    fn phase_decides_what_the_wire_number_means() {
        assert_eq!(
            slot_for(CampaignPhase::Voting, 4),
            GreetingSlot::Card(CardPos::new(4))
        );
        assert_eq!(
            slot_for(CampaignPhase::Writing, 4),
            GreetingSlot::Roster(RosterSlot::new(4))
        );
        assert_eq!(
            slot_for(CampaignPhase::Presentation, 4),
            GreetingSlot::Roster(RosterSlot::new(4))
        );
    }

    #[test]
    fn a_row_kept_across_a_phase_change_gets_the_new_meaning_of_its_number() {
        let row = item(7, false, CampaignPhase::Voting);
        assert_eq!(row.slot(), GreetingSlot::Card(CardPos::new(7)));

        let mut update = row.to_api();
        update.ornament_number = 3;
        row.update_from(&update, CampaignPhase::Presentation);

        assert_eq!(row.slot(), GreetingSlot::Roster(RosterSlot::new(3)));
        assert_eq!(row.roster_slot(), Some(RosterSlot::new(3)));
    }

    #[test]
    fn to_api_round_trips_the_wire_number() {
        let row = item(7, false, CampaignPhase::Voting);
        assert_eq!(row.to_api().ornament_number, 7);
    }

    #[test]
    fn voting_own_greeting_ignores_a_coinciding_roster_slot() {
        // Роль участника №2, но на карточке №2 чужое поздравление; своё — на карточке №5.
        let greetings = vec![
            item(2, false, CampaignPhase::Voting),
            item(5, true, CampaignPhase::Voting),
        ];
        assert_eq!(
            own_greeting_slot(&greetings, RosterSlot::new(2)),
            Some(GreetingSlot::Card(CardPos::new(5)))
        );
    }

    #[test]
    fn voting_without_own_greeting_never_falls_back_to_a_card_with_the_same_number() {
        let greetings = vec![item(2, false, CampaignPhase::Voting)];
        assert_eq!(own_greeting_slot(&greetings, RosterSlot::new(2)), None);
    }

    #[test]
    fn writing_and_presentation_find_own_greeting_by_roster_slot() {
        let greetings = vec![item(2, false, CampaignPhase::Presentation)];
        assert_eq!(
            own_greeting_slot(&greetings, RosterSlot::new(2)),
            Some(GreetingSlot::Roster(RosterSlot::new(2)))
        );
    }
}

#[cfg(test)]
mod campaign_stats_tests {
    use super::{CampaignStats, Participant};

    fn participant(submitted: bool, photo: bool, activated: bool, likes: usize) -> Participant {
        Participant {
            ornament_number: 1,
            activated,
            submitted,
            revoked: false,
            online: false,
            filling: false,
            display_name: None,
            surname: None,
            first_name: None,
            avatar_filename: photo.then(|| "avatar.webp".to_owned()),
            created_at: 0,
            used_at: None,
            like_count: likes,
        }
    }

    #[test]
    fn aggregates_campaign_stats_in_one_pass() {
        let participants = [
            participant(true, true, true, 3),
            participant(false, false, true, 2),
            participant(true, true, false, 1),
        ];

        assert_eq!(
            CampaignStats::from(participants.as_slice()),
            CampaignStats {
                greetings: 2,
                photos: 2,
                likes: 6,
                activated: 2,
            }
        );
    }

    #[test]
    fn empty_campaign_stats_are_zeroed() {
        assert_eq!(CampaignStats::from([].as_slice()), CampaignStats::default());
    }
}
