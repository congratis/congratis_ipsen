//! Левая панель: создание и выбор кампании.

use crate::prelude::*;
use crate::state::AppState;
use crate::styles;
use crate::views::admin::campaigns::{campaigns_panel, create_named_campaign_panel};

pub(crate) fn sidebar(state: AppState) -> Dom {
    let search = Mutable::new(String::new());
    html!("aside", {
        .class(styles::adm_sidebar())
        .child(create_named_campaign_panel(state.clone()))
        .child(campaigns_panel(state, search))
    })
}
