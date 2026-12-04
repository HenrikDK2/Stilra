//! Blocking driver for the standalone probe and its private-server flow.
use std::{collections::VecDeque, io, os::unix::net::UnixStream};
use wm_x11::{Connection, Event, Packet, Reply, wm::Atoms};
pub struct Driver {
    pub c: Connection,
    events: VecDeque<Event>,
}

impl Driver {
    pub fn new(stream: UnixStream, cookie: Option<&[u8]>) -> io::Result<Self> {
        let mode = stream.try_clone()?;
        let mut c = Connection::new(stream, cookie)?;
        mode.set_nonblocking(false)?;
        c.flush()?;
        loop {
            c.read()?;
            if matches!(c.next_packet()?, Some(Packet::Ready)) {
                break;
            }
        }
        Ok(Self {
            c,
            events: VecDeque::new(),
        })
    }

    pub fn reply<T>(
        &mut self,
        seq: u16,
        parse: impl FnOnce(Reply<'_>) -> io::Result<T>,
    ) -> io::Result<T> {
        self.c.flush()?;
        loop {
            match self.c.next_packet()? {
                Some(Packet::Reply(r)) if r.sequence == seq => return parse(r),
                Some(Packet::Event(e)) => self.events.push_back(e),
                Some(p) => return Err(io::Error::other(format!("{p:?}"))),
                None => {
                    self.c.read()?;
                }
            }
        }
    }

    pub fn event(&mut self) -> io::Result<Event> {
        self.c.flush()?;
        if let Some(e) = self.events.pop_front() {
            return Ok(e);
        }
        loop {
            match self.c.next_packet()? {
                Some(Packet::Event(e)) => return Ok(e),
                Some(p) => return Err(io::Error::other(format!("{p:?}"))),
                None => {
                    self.c.read()?;
                }
            }
        }
    }

    pub fn atoms(&mut self) -> io::Result<Atoms> {
        let mut ids = Vec::new();
        for name in Atoms::NAMES {
            let seq = self.c.intern_atom(name.as_bytes(), false)?;
            ids.push(self.reply(seq, |r| Ok(r.id()))?)
        }
        Atoms::from_ids(&ids).ok_or_else(|| io::Error::other("missing atom"))
    }
}
