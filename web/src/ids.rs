//! Типизированные «номера», которые на проводе выглядят одинаково (`ornament_number: i16`),
//! но означают разное. Смешать их теперь нельзя: компилятор не даст сравнить
//! слот участника с позицией карточки или позицией шара на ёлке.
//!
//! * [`RosterSlot`] — слот участника в кампании (Writing и Presentation).
//! * [`CardPos`] — позиция карточки в сайдбаре Voting. Сервер синтезирует её из
//!   сессионной перестановки (`voting_order_key`), у каждого участника она своя.
//! * [`TreePos`] — номер шара на ёлке. В Voting это место поздравления в
//!   лексикографическом порядке `id` (одинаково у всех), в остальных фазах — слот участника.

use std::fmt;

macro_rules! number_newtype {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub(crate) struct $name(i16);

        impl $name {
            pub(crate) const fn new(number: i16) -> Self {
                Self(number)
            }

            pub(crate) const fn get(self) -> i16 {
                self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(f)
            }
        }
    };
}

number_newtype!(
    /// Слот участника в кампании.
    RosterSlot
);
number_newtype!(
    /// Позиция карточки в сессионной перестановке Voting.
    CardPos
);
number_newtype!(
    /// Номер шара на ёлке (с единицы).
    TreePos
);

impl TreePos {
    /// Вне Voting шар на ёлке — это слот участника.
    pub(crate) const fn of_roster(slot: RosterSlot) -> Self {
        Self(slot.get())
    }
}

/// Ключ поздравления для диалога и лайков: «чей это номер» указан в самом значении.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum GreetingSlot {
    Roster(RosterSlot),
    Card(CardPos),
}

impl GreetingSlot {
    /// Номер в том виде, в каком он приходит с сервера. Только для границы с API.
    pub(crate) const fn wire(self) -> i16 {
        match self {
            Self::Roster(slot) => slot.get(),
            Self::Card(pos) => pos.get(),
        }
    }

    pub(crate) const fn roster(self) -> Option<RosterSlot> {
        match self {
            Self::Roster(slot) => Some(slot),
            Self::Card(_) => None,
        }
    }
}

/// Единственное определение порядка шаров на ёлке в Voting: `id` по возрастанию.
/// Одинаково у всех участников и не зависит от сессионной перестановки карточек.
/// Всё, что говорит «место на ёлке» (таблица шаров, свой шар, обход диалога),
/// опирается на эту функцию. `id` уникальны, поэтому нестабильная сортировка безопасна.
pub(crate) fn sort_tree_order<T>(items: &mut [T], id: impl Fn(&T) -> &str) {
    items.sort_unstable_by(|left, right| id(left).cmp(id(right)));
}

/// Порядок обхода в диалоге: в Voting — по шарам на ёлке, иначе — как в списке.
pub(crate) fn dialog_order<T: Clone>(voting: bool, items: &[T], id: impl Fn(&T) -> &str) -> Vec<T> {
    let mut ordered = items.to_vec();
    if voting {
        sort_tree_order(&mut ordered, id);
    }
    ordered
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tree_order_ignores_the_input_permutation() {
        let mut one = ["c", "a", "b"];
        let mut other = ["b", "c", "a"];
        sort_tree_order(&mut one, |id| id);
        sort_tree_order(&mut other, |id| id);
        assert_eq!(one, ["a", "b", "c"]);
        assert_eq!(other, one);
    }

    #[test]
    fn roster_slot_and_card_pos_with_equal_numbers_are_different_keys() {
        let roster = GreetingSlot::Roster(RosterSlot::new(3));
        let card = GreetingSlot::Card(CardPos::new(3));
        assert_ne!(roster, card);
        assert_eq!(roster.wire(), card.wire());
        assert_eq!(roster.roster(), Some(RosterSlot::new(3)));
        assert_eq!(card.roster(), None);
    }

    #[test]
    fn voting_dialog_order_follows_the_tree_not_the_sidebar() {
        let sidebar = ["c", "a", "b"];
        let voting = dialog_order(true, &sidebar, |id| id);
        assert_eq!(voting, ["a", "b", "c"]);
        let other = dialog_order(false, &sidebar, |id| id);
        assert_eq!(other, sidebar);
    }
}
