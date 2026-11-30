//! Вкладки ленты поздравлений и рейтинга по лайкам.

use super::own_ornament;
use crate::data::toggle_greeting_like;
use crate::dialog::{open_dialog, remember_dialog_trigger};
use crate::prelude::*;
use crate::state::AppState;
use crate::views::components::avatar_dom;
