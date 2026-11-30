//! Админка: участники кампании.

use crate::api::{post_empty, post_json};
use crate::data::{load_campaign_participants, load_campaigns};
use crate::dialog::open_dialog;
use crate::models::{CampaignAdminItem, CreatedInvitation, InvitationLink, Participant};
use crate::prelude::*;
use crate::state::{AppState, ParticipantFilter};
use crate::styles;
use crate::util::set_note;
use crate::views::admin::campaigns::delete_campaign_dialog;
use crate::views::admin::detail::campaign_detail;
use crate::views::components::avatar_dom;
