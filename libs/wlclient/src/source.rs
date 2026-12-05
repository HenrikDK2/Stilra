//! The Wayland connection as one readiness source in the app's poll.

use std::{
    io::ErrorKind,
    os::fd::{AsFd, BorrowedFd},
};

use wayland_client::{
    Connection, Dispatch, EventQueue, QueueHandle,
    backend::{ReadEventsGuard, WaylandError},
    globals::{GlobalListContents, registry_queue_init},
    protocol::wl_registry,
};

use stilra_sys::event::Poll;

use crate::{Error, Globals};

/// Connection plus event queue, driven from the app's own poll loop.
///
/// Each loop turn: [`dispatch`](Self::dispatch) queued events, do app work,
/// [`prepare`](Self::prepare) (flush and arm the read), wait on the poll,
/// then hand the woken token to [`ready`](Self::ready).
///
/// The source asks the poll for writability only while a flush would block,
/// so an idle connection adds no wakeups and no syscalls beyond the flush.
///
/// ```no_run
/// use stilra_wlclient::Source;
/// use stilra_wlclient::Poll;
///
/// struct App;
/// stilra_wlclient::delegate_core!(App);
/// stilra_wlclient::delegate_registry!(App);
///
/// const WAYLAND: u64 = 1;
///
/// # fn main() -> Result<(), stilra_wlclient::Error> {
/// let (mut source, _globals) = Source::<App>::connect()?;
/// let poll = Poll::new()?;
/// let mut app = App;
/// source.watch(&poll, WAYLAND)?;
///
/// loop {
///     source.dispatch(&mut app)?;
///
///     // App work: paint, start jobs, arm deadlines.
///
///     if !source.prepare(&poll)? {
///         continue;
///     }
///
///     let token = poll.wait()?;
///
///     if source.ready(token)? {
///         continue;
///     }
///
///     // Handle the app's other tokens.
/// }
/// # }
/// ```
pub struct Source<D> {
    connection: Connection,
    queue: EventQueue<D>,
    /// Armed read between `prepare` and `ready`.
    read: Option<ReadEventsGuard>,
    /// Poll token of the connection fd; `None` until `watch`.
    token: Option<u64>,
    /// The poll currently reports writability, because a flush blocked.
    writable_interest: bool,
}

impl<D: 'static> Source<D> {
    /// Connect through `WAYLAND_DISPLAY` and list the globals.
    pub fn connect() -> Result<(Self, Globals), Error>
    where
        D: Dispatch<wl_registry::WlRegistry, GlobalListContents>,
    {
        let connection = Connection::connect_to_env()?;
        let (list, queue) = registry_queue_init::<D>(&connection)?;
        Ok((Self::from_queue(connection, queue), Globals::new(list)))
    }

    /// Wrap an existing queue, keeping its registry and object dispatch intact.
    pub fn from_queue(connection: Connection, queue: EventQueue<D>) -> Self {
        Self {
            connection,
            queue,
            read: None,
            token: None,
            writable_interest: false,
        }
    }

    /// Handle for creating protocol objects on this queue.
    pub fn handle(&self) -> QueueHandle<D> {
        self.queue.handle()
    }

    pub fn connection(&self) -> &Connection {
        &self.connection
    }

    /// Report the connection as `token` in `poll`.
    pub fn watch(&mut self, poll: &Poll, token: u64) -> Result<(), Error> {
        poll.watch(self.as_fd(), token)?;
        self.token = Some(token);

        Ok(())
    }

    /// Run handlers for every queued event without blocking.
    pub fn dispatch(&mut self, state: &mut D) -> Result<usize, Error> {
        Ok(self.queue.dispatch_pending(state)?)
    }

    /// Send pending requests and wait for all their replies.
    pub fn roundtrip(&mut self, state: &mut D) -> Result<usize, Error> {
        Ok(self.queue.roundtrip(state)?)
    }

    /// Flush, read and dispatch, blocking until at least one event; for apps without a poll.
    pub fn blocking_dispatch(&mut self, state: &mut D) -> Result<usize, Error> {
        Ok(self.queue.blocking_dispatch(state)?)
    }

    /// Flush requests and arm the read before the app sleeps.
    ///
    /// Returns `false` when events are already queued: dispatch again
    /// instead of waiting. Requires [`watch`](Self::watch).
    pub fn prepare(&mut self, poll: &Poll) -> Result<bool, Error> {
        self.flush(poll)?;
        self.read = self.queue.prepare_read();

        Ok(self.read.is_some())
    }

    pub(crate) fn cancel_read(&mut self) {
        self.read = None;
    }

    /// Finish a wait that returned `token`.
    ///
    /// Reads the socket when `token` is the connection's and returns `true`;
    /// otherwise cancels the armed read and returns `false`.
    pub fn ready(&mut self, token: u64) -> Result<bool, Error> {
        let read = self.read.take();

        if Some(token) != self.token {
            return Ok(false);
        }

        let Some(read) = read else {
            return Ok(true);
        };

        match read.read() {
            Ok(_) => Ok(true),
            // A writability wake, or another reader took the events.
            Err(WaylandError::Io(error)) if error.kind() == ErrorKind::WouldBlock => Ok(true),
            Err(error) => Err(error.into()),
        }
    }

    /// Flush, and keep writability interest exactly while the socket is full.
    fn flush(&mut self, poll: &Poll) -> Result<(), Error> {
        let blocked = match self.connection.flush() {
            Ok(()) => false,
            Err(WaylandError::Io(error)) if error.kind() == ErrorKind::WouldBlock => true,
            Err(error) => return Err(error.into()),
        };

        if blocked != self.writable_interest
            && let Some(token) = self.token
        {
            poll.interest(self.as_fd(), token, true, blocked)?;
            self.writable_interest = blocked;
        }

        Ok(())
    }
}

impl<D> AsFd for Source<D> {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.connection.as_fd()
    }
}
