use crate::features::runtime::PresenceUpdate;
use christmas_greetings::store::GreetingEvent;
use tokio::sync::broadcast;

pub(crate) fn greeting_events() -> broadcast::Sender<GreetingEvent> {
    broadcast::channel(256).0
}

pub(crate) fn presence_events() -> broadcast::Sender<PresenceUpdate> {
    broadcast::channel(512).0
}
