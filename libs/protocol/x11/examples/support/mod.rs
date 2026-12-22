//! Blocking driver for the standalone probe and its private-server flow.
use std::{collections::VecDeque, io, os::unix::net::UnixStream};
use stilra_x11::{Connection, Event, Packet, Reply, wm::Atoms};

/// A connection that blocks for replies and queues events seen meanwhile.
pub struct Driver {
    pub connection: Connection,
    /// Events that arrived while waiting for a reply, oldest first.
    events: VecDeque<Event>,
}

impl Driver {
    /// Completes the setup handshake with blocking I/O, then switches to
    /// the nonblocking connection state machine.
    pub fn new(stream: UnixStream, cookie: Option<&[u8]>) -> io::Result<Self> {
        let blocking_mode = stream.try_clone()?;
        let mut connection = Connection::new(stream, cookie)?;
        blocking_mode.set_nonblocking(false)?;
        connection.flush()?;

        loop {
            connection.read()?;

            if matches!(connection.next_packet()?, Some(Packet::Ready)) {
                break;
            }
        }

        Ok(Self {
            connection,
            events: VecDeque::new(),
        })
    }

    /// Flushes, then waits for the reply to `sequence`, queueing events.
    pub fn reply<T>(
        &mut self,
        sequence: u16,
        parse: impl FnOnce(Reply<'_>) -> io::Result<T>,
    ) -> io::Result<T> {
        self.connection.flush()?;

        loop {
            match self.connection.next_packet()? {
                Some(Packet::Reply(reply)) if reply.sequence == sequence => return parse(reply),
                Some(Packet::Event(event)) => self.events.push_back(event),
                Some(packet) => return Err(io::Error::other(format!("{packet:?}"))),
                None => {
                    self.connection.read()?;
                }
            }
        }
    }

    /// Flushes, then returns the next event, queued ones first.
    pub fn event(&mut self) -> io::Result<Event> {
        self.connection.flush()?;

        if let Some(event) = self.events.pop_front() {
            return Ok(event);
        }

        loop {
            match self.connection.next_packet()? {
                Some(Packet::Event(event)) => return Ok(event),
                Some(packet) => return Err(io::Error::other(format!("{packet:?}"))),
                None => {
                    self.connection.read()?;
                }
            }
        }
    }

    /// Interns every name in `Atoms::NAMES`.
    pub fn atoms(&mut self) -> io::Result<Atoms> {
        let mut ids = Vec::new();

        for name in Atoms::NAMES {
            let sequence = self.connection.intern_atom(name.as_bytes(), false)?;
            ids.push(self.reply(sequence, |reply| Ok(reply.id()))?)
        }

        Atoms::from_ids(&ids).ok_or_else(|| io::Error::other("missing atom"))
    }
}
