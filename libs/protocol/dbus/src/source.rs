use crate::{Connection, Message};
use std::{io, os::fd::AsFd, sync::Arc};
use stilra_sys::event::Poll;

/// A D-Bus connection registered in a poll. Watches writability only while
/// output is queued and can make progress.
///
/// ```no_run
/// use std::sync::Arc;
/// use stilra_dbus::{BusSource, Connection, ObjectServer};
/// use stilra_sys::event::Poll;
///
/// # fn example(mut objects: ObjectServer) -> std::io::Result<()> {
/// let poll = Arc::new(Poll::new()?);
/// let mut bus = BusSource::new(Connection::session()?, poll.clone(), 0)?;
/// loop {
///     poll.wait()?;
///     bus.dispatch(|bus, message| {
///         for reply in objects.dispatch(&message) {
///             bus.send(reply)?;
///         }
///         Ok(())
///     })?;
/// }
/// # }
/// ```
pub struct BusSource {
    bus: Connection,
    poll: Arc<Poll>,
    token: u64,
    writable: bool,
}

impl BusSource {
    pub fn new(bus: Connection, poll: Arc<Poll>, token: u64) -> io::Result<Self> {
        let writable = bus.wants_write();
        poll.watch_service(bus.as_fd(), token, true, writable, false)?;

        Ok(Self {
            bus,
            poll,
            token,
            writable,
        })
    }

    pub fn send(&mut self, message: Message) -> io::Result<u32> {
        let serial = self.bus.send(message)?;
        self.update_interest()?;

        Ok(serial)
    }

    pub(crate) fn command<R>(
        &mut self,
        send: impl FnOnce(&mut Connection) -> io::Result<R>,
    ) -> io::Result<R> {
        let result = send(&mut self.bus);
        let interest = self.update_interest();
        result.and_then(|value| interest.map(|()| value))
    }

    pub(crate) fn read(&mut self) -> io::Result<Vec<Message>> {
        self.command(|bus| {
            bus.flush()?;
            bus.poll_read()
        })
    }

    /// Drain incoming messages and flush queued output after a readiness event.
    pub fn dispatch(
        &mut self,
        mut handle: impl FnMut(&mut Connection, Message) -> io::Result<()>,
    ) -> io::Result<()> {
        for message in self.bus.poll_read()? {
            handle(&mut self.bus, message)?;
        }

        self.bus.flush()?;
        self.update_interest()
    }

    fn update_interest(&mut self) -> io::Result<()> {
        let writable = self.bus.wants_write();

        if self.writable != writable {
            self.poll
                .interest(self.bus.as_fd(), self.token, true, writable)?;
            self.writable = writable;
        }

        Ok(())
    }
}
