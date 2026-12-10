//! Чистые правила поведения шаров ёлки по фазам кампании.
//!
//! Единственный источник истины для «что делает клик», «видна ли легенда»,
//! «можно ли открывать форму». Ни DOM, ни `Mutable` здесь нет: решение —
//! функция от снимка фактов, поэтому оно тестируется без браузера.

use crate::ids::{sort_tree_order, GreetingSlot, TreePos};
use congratis_api_types::campaigns::CampaignPhase;
use congratis_api_types::greetings::GreetingsResponse;
use std::collections::BTreeMap;
use std::rc::Rc;

pub(crate) const NOTE_SUBMISSIONS_CLOSED: &str = "Приём поздравлений завершён";
pub(crate) const NOTE_ALREADY_SENT: &str = "Поздравление уже отправлено";
pub(crate) const NOTE_FREE_ORNAMENT: &str = "Этот шар пока свободен";

/// Фаза из проекции; `None` — проекция ещё не загружена.
pub(crate) fn phase_of(projection: &Option<GreetingsResponse>) -> Option<CampaignPhase> {
    projection.as_ref().map(GreetingsResponse::phase)
}

/// Проекция загружена и находится в Voting.
pub(crate) fn is_voting(projection: &Option<GreetingsResponse>) -> bool {
    phase_of(projection) == Some(CampaignPhase::Voting)
}

/// Писать поздравление можно только в Writing.
pub(crate) fn can_submit(phase: Option<CampaignPhase>) -> bool {
    phase == Some(CampaignPhase::Writing)
}

/// Диалог формы открыт, только если он запрошен И фаза это допускает.
pub(crate) fn submission_dialog_open(requested: bool, phase: Option<CampaignPhase>) -> bool {
    requested && can_submit(phase)
}

/// Что делает клик по шару.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ClickIntent {
    OpenGreeting(GreetingSlot),
    OpenForm,
    Note(&'static str),
    Inert,
}

/// Снимок фактов на момент клика.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ClickFacts {
    pub(crate) phase: Option<CampaignPhase>,
    /// Это шар текущего участника.
    pub(crate) mine: bool,
    /// Ключ поздравления, которое открывается по этому шару (если есть).
    pub(crate) greeting: Option<GreetingSlot>,
    /// Для этого шара в ленте активности есть отправленное поздравление.
    pub(crate) activity_filled: bool,
}

pub(crate) fn click_intent(facts: ClickFacts) -> ClickIntent {
    if let Some(slot) = facts.greeting {
        return ClickIntent::OpenGreeting(slot);
    }
    match facts.phase {
        Some(CampaignPhase::Writing) => {
            if facts.mine {
                ClickIntent::OpenForm
            } else if facts.activity_filled {
                ClickIntent::Note(NOTE_ALREADY_SENT)
            } else {
                ClickIntent::Note(NOTE_FREE_ORNAMENT)
            }
        }
        Some(CampaignPhase::Voting) | None => ClickIntent::Inert,
        Some(CampaignPhase::Presentation) => {
            if facts.mine {
                ClickIntent::Note(NOTE_SUBMISSIONS_CLOSED)
            } else {
                ClickIntent::Inert
            }
        }
    }
}

/// Срез одного поздравления, нужный правилам дерева: без реактивных ячеек и текста.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GreetingRow {
    pub(crate) id: String,
    pub(crate) slot: GreetingSlot,
    /// Поздравление текущего участника.
    pub(crate) mine: bool,
}

/// Поздравления в порядке шаров на ёлке (`sort_tree_order`). Порядок считается один раз при
/// создании, поэтому таблица шаров и позиция своего шара читают его без своих сортировок и
/// аллокаций. Тип не даёт передать несортированный срез. Клон дешёвый (`Rc`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct TreeRows(Rc<[GreetingRow]>);

impl TreeRows {
    pub(crate) fn new(mut rows: Vec<GreetingRow>) -> Self {
        sort_tree_order(&mut rows, |row| row.id.as_str());
        Self(rows.into())
    }
}

/// Номер шара по индексу в порядке ёлки: места нумеруются с единицы.
fn pos_at(index: usize) -> Option<TreePos> {
    i16::try_from(index + 1).ok().map(TreePos::new)
}

/// Таблица «шар на ёлке -> поздравление, которое он открывает».
///
/// В Voting шары — анонимные места 1..N в порядке ёлки (одинаково у всех, не зависит
/// от сессионной перестановки карточек). В остальных фазах шар — это слот участника,
/// поэтому в таблицу попадают только поздравления с ключом `Roster`.
pub(crate) fn greeting_slots_by_pos(
    voting: bool,
    rows: &TreeRows,
) -> BTreeMap<TreePos, GreetingSlot> {
    if voting {
        rows.0
            .iter()
            .enumerate()
            .filter_map(|(index, row)| Some((pos_at(index)?, row.slot)))
            .collect()
    } else {
        rows.0
            .iter()
            .filter_map(|row| Some((TreePos::of_roster(row.slot.roster()?), row.slot)))
            .collect()
    }
}

/// Шар собственного поздравления на ёлке в Voting.
pub(crate) fn own_greeting_pos(rows: &TreeRows) -> Option<TreePos> {
    pos_at(rows.0.iter().position(|row| row.mine)?)
}

/// Какая легенда показывается поверх ёлки; `None` — легенда скрыта.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Legend {
    Writing,
    Voting,
}

pub(crate) fn legend(phase: Option<CampaignPhase>) -> Option<Legend> {
    match phase {
        Some(CampaignPhase::Writing) => Some(Legend::Writing),
        Some(CampaignPhase::Voting) => Some(Legend::Voting),
        Some(CampaignPhase::Presentation) | None => None,
    }
}

/// Текст на шаре: «вы» у своего, «+» только у свободных в Writing.
pub(crate) fn ornament_text(
    mine: bool,
    filled: bool,
    phase: Option<CampaignPhase>,
) -> &'static str {
    if mine {
        "вы"
    } else if !filled && phase == Some(CampaignPhase::Writing) {
        "+"
    } else {
        ""
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::{CardPos, RosterSlot};
    use CampaignPhase::{Presentation, Voting, Writing};

    fn slot(number: i16) -> GreetingSlot {
        GreetingSlot::Roster(RosterSlot::new(number))
    }

    fn card(number: i16) -> GreetingSlot {
        GreetingSlot::Card(CardPos::new(number))
    }

    fn facts(
        phase: Option<CampaignPhase>,
        mine: bool,
        greeting: Option<i16>,
        activity_filled: bool,
    ) -> ClickFacts {
        ClickFacts {
            phase,
            mine,
            greeting: greeting.map(slot),
            activity_filled,
        }
    }

    #[test]
    fn only_writing_allows_submission() {
        assert!(can_submit(Some(Writing)));
        assert!(!can_submit(Some(Voting)));
        assert!(!can_submit(Some(Presentation)));
        assert!(!can_submit(None));
    }

    #[test]
    fn submission_dialog_closes_when_phase_leaves_writing() {
        assert!(submission_dialog_open(true, Some(Writing)));
        assert!(!submission_dialog_open(true, Some(Voting)));
        assert!(!submission_dialog_open(true, Some(Presentation)));
        assert!(!submission_dialog_open(false, Some(Writing)));
    }

    #[test]
    fn writing_clicks() {
        let p = Some(Writing);
        assert_eq!(
            click_intent(facts(p, true, None, false)),
            ClickIntent::OpenForm
        );
        assert_eq!(
            click_intent(facts(p, true, Some(3), true)),
            ClickIntent::OpenGreeting(slot(3))
        );
        assert_eq!(
            click_intent(facts(p, false, None, true)),
            ClickIntent::Note(NOTE_ALREADY_SENT)
        );
        assert_eq!(
            click_intent(facts(p, false, None, false)),
            ClickIntent::Note(NOTE_FREE_ORNAMENT)
        );
    }

    #[test]
    fn voting_clicks_open_greetings_only() {
        let p = Some(Voting);
        assert_eq!(
            click_intent(ClickFacts {
                greeting: Some(card(2)),
                ..facts(p, false, None, true)
            }),
            ClickIntent::OpenGreeting(card(2))
        );
        assert_eq!(
            click_intent(ClickFacts {
                greeting: Some(card(1)),
                ..facts(p, true, None, true)
            }),
            ClickIntent::OpenGreeting(card(1))
        );
        assert_eq!(
            click_intent(facts(p, false, None, false)),
            ClickIntent::Inert
        );
        assert_eq!(
            click_intent(facts(p, true, None, false)),
            ClickIntent::Inert
        );
    }

    #[test]
    fn presentation_never_opens_the_form() {
        let p = Some(Presentation);
        assert_eq!(
            click_intent(facts(p, true, None, false)),
            ClickIntent::Note(NOTE_SUBMISSIONS_CLOSED)
        );
        assert_eq!(
            click_intent(facts(p, false, None, false)),
            ClickIntent::Inert
        );
        assert_eq!(
            click_intent(facts(p, false, Some(5), true)),
            ClickIntent::OpenGreeting(slot(5))
        );
        assert_eq!(
            click_intent(facts(p, true, Some(1), true)),
            ClickIntent::OpenGreeting(slot(1))
        );
    }

    #[test]
    fn unloaded_projection_is_inert() {
        assert_eq!(
            click_intent(facts(None, true, None, false)),
            ClickIntent::Inert
        );
    }

    /// Строки в произвольном порядке прихода; `mine_id` помечает собственное поздравление.
    fn rows(rows: &[(&str, GreetingSlot)], mine_id: Option<&str>) -> TreeRows {
        TreeRows::new(
            rows.iter()
                .map(|(id, slot)| GreetingRow {
                    id: (*id).to_owned(),
                    slot: *slot,
                    mine: Some(*id) == mine_id,
                })
                .collect(),
        )
    }

    #[test]
    fn tree_rows_do_not_depend_on_arrival_order() {
        let one = rows(&[("c", card(1)), ("a", card(2)), ("b", card(3))], Some("a"));
        let other = rows(&[("b", card(3)), ("c", card(1)), ("a", card(2))], Some("a"));
        assert_eq!(one, other);
    }

    #[test]
    fn own_greeting_pos_is_the_id_order_place_of_my_row() {
        let all = [("c", card(1)), ("a", card(2)), ("b", card(3))];
        assert_eq!(own_greeting_pos(&rows(&all, None)), None);
        // "c" — третье место по id, как бы ни лежала карточка.
        assert_eq!(
            own_greeting_pos(&rows(&all, Some("c"))),
            Some(TreePos::new(3))
        );
        assert_eq!(
            own_greeting_pos(&rows(&all, Some("a"))),
            Some(TreePos::new(1))
        );
    }

    #[test]
    fn own_greeting_pos_of_empty_rows_is_none() {
        assert_eq!(own_greeting_pos(&TreeRows::default()), None);
    }

    #[test]
    fn voting_positions_follow_id_order_not_the_card_permutation() {
        // Карточки приходят в сессионном порядке (c, a, b), а шары — по возрастанию id.
        let table = greeting_slots_by_pos(
            true,
            &rows(&[("c", card(1)), ("a", card(2)), ("b", card(3))], None),
        );
        assert_eq!(table.get(&TreePos::new(1)), Some(&card(2)));
        assert_eq!(table.get(&TreePos::new(2)), Some(&card(3)));
        assert_eq!(table.get(&TreePos::new(3)), Some(&card(1)));
        assert_eq!(table.get(&TreePos::new(0)), None);
        assert_eq!(table.get(&TreePos::new(4)), None);
    }

    #[test]
    fn roster_positions_are_participant_slots() {
        let table = greeting_slots_by_pos(false, &rows(&[("x", slot(7)), ("y", slot(2))], None));
        assert_eq!(table.len(), 2);
        assert_eq!(table.get(&TreePos::new(7)), Some(&slot(7)));
        assert_eq!(table.get(&TreePos::new(2)), Some(&slot(2)));
        assert_eq!(table.get(&TreePos::new(1)), None);
    }

    #[test]
    fn card_slots_never_leak_into_the_roster_table() {
        assert!(greeting_slots_by_pos(false, &rows(&[("x", card(1))], None)).is_empty());
    }

    #[test]
    fn empty_input_gives_empty_table() {
        let empty = TreeRows::default();
        assert!(greeting_slots_by_pos(true, &empty).is_empty());
        assert!(greeting_slots_by_pos(false, &empty).is_empty());
    }

    #[test]
    fn legend_is_hidden_outside_writing_and_voting() {
        assert_eq!(legend(Some(Writing)), Some(Legend::Writing));
        assert_eq!(legend(Some(Voting)), Some(Legend::Voting));
        assert_eq!(legend(Some(Presentation)), None);
        assert_eq!(legend(None), None);
    }

    #[test]
    fn plus_marker_exists_only_for_free_writing_ornaments() {
        assert_eq!(ornament_text(false, false, Some(Writing)), "+");
        assert_eq!(ornament_text(false, true, Some(Writing)), "");
        assert_eq!(ornament_text(false, false, Some(Voting)), "");
        assert_eq!(ornament_text(false, false, Some(Presentation)), "");
        assert_eq!(ornament_text(true, false, Some(Presentation)), "вы");
    }
}
