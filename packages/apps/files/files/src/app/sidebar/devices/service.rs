use std::{io, os::fd::AsFd, rc::Rc};

use stilra_dbus::{Connection, Message};
use stilra_sys::event::Poll;
use stilra_udisks::{Action, Client, Outcome};

const BUS: u64 = 0;

pub(super) struct Link {
    pub client: Client,
    bus: Connection,
    poll: Rc<Poll>,
    writable: bool,
}

impl Link {
    pub fn open(poll: Rc<Poll>) -> io::Result<Self> {
        let mut bus = Connection::system()?;
        let client = Client::attach(&mut bus)?;
        let writable = bus.wants_write();
        poll.watch_service(bus.as_fd(), BUS, true, writable, false)?;

        Ok(Self {
            client,
            bus,
            poll,
            writable,
        })
    }

    pub fn ready(
        &mut self,
        mut received: impl FnMut(&Message),
    ) -> io::Result<(bool, Vec<Outcome>)> {
        self.bus.flush()?;
        let mut changed = false;
        let mut finished = Vec::new();

        for mut message in self.bus.poll_read()? {
            received(&message);
            let (updated, outcome) = self.client.dispatch(&mut self.bus, &mut message)?;
            changed |= updated;
            finished.extend(outcome);
        }

        self.update_interest()?;
        Ok((changed, finished))
    }

    pub fn start(&mut self, drive: &str, action: Action) -> io::Result<bool> {
        let started = self.client.start(&mut self.bus, drive, action)?;
        self.update_interest()?;

        Ok(started)
    }

    fn update_interest(&mut self) -> io::Result<()> {
        let writable = self.bus.wants_write();

        if self.writable != writable {
            self.poll.interest(self.bus.as_fd(), BUS, true, writable)?;
            self.writable = writable;
        }

        Ok(())
    }
}
