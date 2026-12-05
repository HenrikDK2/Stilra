use std::{
    collections::HashMap,
    io,
    os::fd::{AsFd, BorrowedFd},
};

use crate::{Connection, Kind, Message};

/// Tracks typed context for outgoing D-Bus calls on one connection.
///
/// ```no_run
/// use stilra_dbus::{Message, ReplyBus};
///
/// # fn example(request: Message) -> std::io::Result<()> {
/// let mut bus = ReplyBus::session()?;
/// bus.call(request, "refresh")?;
/// // After the socket becomes ready:
/// for message in bus.read()? {
///     if let Some(context) = bus.take_awaiting(&message) {
///         println!("{context}: {:?}", message.kind);
///     }
/// }
/// # Ok(())
/// # }
/// ```
pub struct ReplyBus<T> {
    connection: Connection,
    awaiting: HashMap<u32, T>,
}

impl<T> ReplyBus<T> {
    pub fn session() -> io::Result<Self> {
        Ok(Self::new(Connection::session()?))
    }

    pub fn new(connection: Connection) -> Self {
        Self {
            connection,
            awaiting: HashMap::new(),
        }
    }

    /// The raw connection, for helpers that track their own replies (`own_name`, `NameWatch`).
    pub fn connection_mut(&mut self) -> &mut Connection {
        &mut self.connection
    }

    /// Sends a call and remembers what its reply means.
    pub fn call(&mut self, message: Message, awaiting: T) -> io::Result<()> {
        let serial = self.connection.send(message)?;

        self.awaiting.insert(serial, awaiting);

        Ok(())
    }

    /// Sends a reply, error or signal.
    pub fn send(&mut self, message: Message) -> io::Result<()> {
        self.connection.send(message).map(drop)
    }

    pub fn wants_write(&self) -> bool {
        self.connection.wants_write()
    }

    /// Flushes queued output and reads every complete message.
    pub fn read(&mut self) -> io::Result<Vec<Message>> {
        self.connection.flush()?;
        self.connection.poll_read()
    }

    /// Takes the bookkeeping entry for a return or error, if it is ours.
    pub fn take_awaiting(&mut self, message: &Message) -> Option<T> {
        if !matches!(message.kind, Kind::Return | Kind::Error) {
            return None;
        }

        self.awaiting.remove(&message.reply_serial?)
    }
}

impl<T> AsFd for ReplyBus<T> {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.connection.as_fd()
    }
}
