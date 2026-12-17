//! Event dispatch for in-process Wayland clients on nonblocking sockets.

use std::io;
use wayland_client::{DispatchError, EventQueue, backend::WaylandError};

/// Reads available events and dispatches them, including events already queued.
/// The caller owns request flushing and advancement of the compositor.
pub(crate) fn dispatch_available<State>(
    queue: &mut EventQueue<State>,
    state: &mut State,
) -> Result<(), DispatchError> {
    if let Some(guard) = queue.prepare_read() {
        match guard.read() {
            Ok(_) => {}
            Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => {}
            Err(error) => return Err(error.into()),
        }
    }

    queue.dispatch_pending(state).map(|_| ())
}

#[cfg(feature = "unit-tests")]
mod tests;
