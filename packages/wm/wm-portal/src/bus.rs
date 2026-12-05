//! Session bus connection with reply bookkeeping.
//!
//! Every outgoing call records what its reply means; incoming returns and
//! errors are matched by reply serial. Write interest follows `wants_write`.
use std::{
    collections::HashMap,
    io,
    os::fd::{AsFd, BorrowedFd},
};

use stilra_dbus::{Connection, Kind, Message};

/// What a pending method call's reply is for.
#[derive(Debug)]
pub enum Awaiting {
    Environment(crate::environment::Step),
    Scope {
        unit: String,
    },
    Revoke(crate::revoke::Step),
    /// Reply carries nothing the portal acts on (AddMatch).
    Nothing,
}

pub struct Bus {
    connection: Connection,
    awaiting: HashMap<u32, Awaiting>,
}

impl Bus {
    pub fn session() -> io::Result<Self> {
        Ok(Self {
            connection: Connection::session()?,
            awaiting: HashMap::new(),
        })
    }

    /// The raw connection, for helpers that track their own replies (`own_name`, `NameWatch`).
    pub fn connection_mut(&mut self) -> &mut Connection {
        &mut self.connection
    }

    /// Sends a call and remembers what its reply means.
    pub fn call(&mut self, message: Message, awaiting: Awaiting) -> io::Result<()> {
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
    pub fn take_awaiting(&mut self, message: &Message) -> Option<Awaiting> {
        if !matches!(message.kind, Kind::Return | Kind::Error) {
            return None;
        }

        self.awaiting.remove(&message.reply_serial?)
    }
}

impl AsFd for Bus {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.connection.as_fd()
    }
}
