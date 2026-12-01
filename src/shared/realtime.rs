use christmas_greetings::store::GreetingEvent;
use congratis_api_types::presence::PresenceMsg;
use tokio::sync::broadcast;

pub(crate) fn greeting_events() -> broadcast::Sender<GreetingEvent> {
    broadcast::channel(256).0
}

pub(crate) fn presence_events() -> broadcast::Sender<PresenceMsg> {
    broadcast::channel(512).0
}
