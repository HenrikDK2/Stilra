use crate::{Connection, ServiceBus, address, connection};
use std::{
    io,
    os::fd::{AsFd, BorrowedFd},
};

use stilra_sys::inotify::Watch;

/// Reopen a D-Bus connection when its filesystem socket is replaced.
///
/// ```no_run
/// use stilra_dbus::{BusEndpoint, ServiceBus};
/// let mut endpoint = BusEndpoint::new(ServiceBus::System)?;
/// let connection = endpoint.connect().or_else(|_| endpoint.recover());
/// # Ok::<(), std::io::Error>(())
/// ```
pub struct BusEndpoint {
    address: String,
    watches: Vec<Watch>,
}

impl BusEndpoint {
    pub fn new(bus: ServiceBus) -> io::Result<Self> {
        Ok(Self {
            address: match bus {
                ServiceBus::System => connection::system_address(),
                ServiceBus::Session => connection::session_address()?,
            },
            watches: Vec::new(),
        })
    }

    pub fn connect(&mut self) -> io::Result<Connection> {
        let connection = Connection::connect(&self.address)?;
        self.watches.clear();

        Ok(connection)
    }

    /// Watch before trying again, so a replacement racing with connect is observed.
    /// Abstract sockets have no filesystem readiness source.
    pub fn recover(&mut self) -> io::Result<Connection> {
        if self.watches.is_empty() {
            self.watches = address::socket_paths(&self.address)
                .filter_map(|path| Watch::new(&path).ok())
                .collect();
        }

        self.connect()
    }

    pub fn watches(&self) -> impl Iterator<Item = BorrowedFd<'_>> {
        self.watches.iter().map(AsFd::as_fd)
    }

    /// Drain ready filesystem events and attempt a connection once if the socket changed.
    pub fn ready(&mut self) -> Option<Connection> {
        let mut changed = false;

        for watch in &mut self.watches {
            changed |= watch.changed().unwrap_or(false);
        }

        changed.then(|| self.connect().ok()).flatten()
    }
}
