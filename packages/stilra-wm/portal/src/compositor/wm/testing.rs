//! Nonblocking construction for private socket fixtures; no environment or roundtrip.
use super::{Connection, State, WmLink};

pub(crate) fn from_connection(connection: Connection) -> WmLink {
    let queue = connection.new_event_queue();
    connection.display().get_registry(&queue.handle(), ());
    WmLink {
        connection,
        queue,
        state: State::default(),
        wants_write: false,
    }
}
