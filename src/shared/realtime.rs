use congratis_api_types::presence::PresenceMsg;
use tokio::sync::broadcast;

pub(crate) fn presence_events() -> broadcast::Sender<PresenceMsg> {
    broadcast::channel(512).0
}
