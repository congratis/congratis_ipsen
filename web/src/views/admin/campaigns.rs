//! Админка: кампании.

use crate::api::{delete_json, post_json};
use crate::data::{load_campaign_participants, load_campaigns};
use crate::dialog::{close_dialog, open_dialog, open_dialog_owned, remember_dialog_trigger};
use crate::models::{CampaignAdminItem, CreateCampaignResponse, InvitationLink};
use crate::prelude::*;
use crate::state::AppState;
use crate::styles;
use crate::util::set_note;
