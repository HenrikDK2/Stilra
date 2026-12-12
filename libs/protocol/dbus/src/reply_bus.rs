use std::{
    collections::HashMap,
    io,
    os::fd::{AsFd, BorrowedFd},
};

use crate::{Connection, Kind, Message};

/// Tracks one service's call context on a shared D-Bus connection.
///
/// Use the same connection for the tracker's lifetime. Check the reply sender
/// before taking its context when the service restricts who may reply.
///
/// ```no_run
/// use stilra_dbus::{Connection, Message, ReplyTracker};
/// # fn example(bus: &mut Connection, request: Message, reply: &Message) -> std::io::Result<()> {
/// let mut refresh = ReplyTracker::default();
/// refresh.call(bus, request, "refresh")?;
/// if let Some(context) = refresh.take_awaiting(reply) {
///     println!("{context}: {:?}", reply.kind);
/// }
/// # Ok(())
/// # }
/// ```
pub struct ReplyTracker<T> {
    awaiting: HashMap<u32, T>,
}

impl<T> Default for ReplyTracker<T> {
    fn default() -> Self {
        Self {
            awaiting: HashMap::new(),
        }
    }
}

impl<T> ReplyTracker<T> {
    /// Send a call and save its reply context.
    pub fn call(&mut self, bus: &mut Connection, message: Message, context: T) -> io::Result<()> {
        self.call_with(bus, message, || context)
    }

    /// Build reply context only after the send succeeds.
    pub fn call_with(
        &mut self,
        bus: &mut Connection,
        message: Message,
        context: impl FnOnce() -> T,
    ) -> io::Result<()> {
        self.awaiting.insert(bus.send(message)?, context());

        Ok(())
    }

    /// Take the context for a return or error, if it is ours.
    pub fn take_awaiting(&mut self, message: &Message) -> Option<T> {
        if !matches!(message.kind, Kind::Return | Kind::Error) {
            return None;
        }

        self.awaiting.remove(&message.reply_serial?)
    }

    /// Take a reply from the service's current owner, or an error from the broker.
    pub fn take_from(&mut self, message: &Message, owner: Option<&str>) -> Option<T> {
        let sender = message.sender.as_deref()?;

        if Some(sender) == owner || message.kind == Kind::Error && sender == "org.freedesktop.DBus"
        {
            return self.take_awaiting(message);
        }

        None
    }

    /// Take a reply only when its sender matches the pending entry's expected owner (or the
    /// bus broker for `Kind::Error`). Wrong-sender replies leave the pending entry intact.
    pub fn take_from_owner(
        &mut self,
        message: &Message,
        owner_of: impl FnOnce(&T) -> Option<&str>,
    ) -> Option<T> {
        if !matches!(message.kind, Kind::Return | Kind::Error) {
            return None;
        }

        let serial = message.reply_serial?;
        let sender = message.sender.as_deref()?;
        let expected = owner_of(self.awaiting.get(&serial)?);

        if Some(sender) == expected
            || message.kind == Kind::Error && sender == "org.freedesktop.DBus"
        {
            return self.awaiting.remove(&serial);
        }

        None
    }

    /// Discard every pending context, for example when a service owner changes.
    pub fn clear(&mut self) {
        self.awaiting.clear();
    }

    /// Keep the pending contexts that match a predicate.
    pub fn retain(&mut self, mut keep: impl FnMut(&T) -> bool) {
        self.awaiting.retain(|_, context| keep(context));
    }

    /// Visit the pending contexts, for example to avoid issuing duplicate requests.
    pub fn values(&self) -> impl Iterator<Item = &T> {
        self.awaiting.values()
    }
}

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
    replies: ReplyTracker<T>,
}

impl<T> ReplyBus<T> {
    pub fn session() -> io::Result<Self> {
        Ok(Self::new(Connection::session()?))
    }

    pub fn new(connection: Connection) -> Self {
        Self {
            connection,
            replies: ReplyTracker::default(),
        }
    }

    /// The raw connection, for helpers that track their own replies (`own_name`, `NameWatch`).
    pub fn connection_mut(&mut self) -> &mut Connection {
        &mut self.connection
    }

    /// Sends a call and remembers what its reply means.
    pub fn call(&mut self, message: Message, awaiting: T) -> io::Result<()> {
        self.replies.call(&mut self.connection, message, awaiting)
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
        self.replies.take_awaiting(message)
    }
}

impl<T> AsFd for ReplyBus<T> {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.connection.as_fd()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn take_from_owner_keeps_pending_entry_when_another_peer_spoofs_serial() {
        let mut tracker = ReplyTracker::default();
        tracker.awaiting.insert(7, ":1.42");

        let mut spoof = Message::call("a.b", "/", "a.b", "M", vec![]).reply(vec![]);
        spoof.reply_serial = Some(7);
        spoof.sender = Some(":1.99".into());
        assert!(
            tracker
                .take_from_owner(&spoof, |owner| Some(*owner))
                .is_none()
        );

        let mut real = Message::call("a.b", "/", "a.b", "M", vec![]).reply(vec![]);
        real.reply_serial = Some(7);
        real.sender = Some(":1.42".into());
        assert_eq!(
            tracker.take_from_owner(&real, |owner| Some(*owner)),
            Some(":1.42")
        );
    }
}
