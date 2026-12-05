//! Readiness-driven logind suspend request.

use crate::State;
use std::{io, os::fd::AsFd};
use stilra_dbus::{Connection, Kind, Message, Value};
use stilra_sys::event::Poll;

pub(crate) const SUSPEND_TOKEN: u64 = 1 << 57;

pub(super) struct Suspend {
    bus: Connection,
    serial: u32,
}

impl Suspend {
    fn request(poll: &Poll) -> io::Result<Self> {
        let mut bus = Connection::system()?;
        let serial = bus.send(Message::call(
            "org.freedesktop.login1",
            "/org/freedesktop/login1",
            "org.freedesktop.login1.Manager",
            "Suspend",
            vec![Value::Bool(false)],
        ))?;

        poll.watch_service(bus.as_fd(), SUSPEND_TOKEN, true, bus.wants_write(), false)?;

        Ok(Self { bus, serial })
    }

    fn ready(&mut self, poll: &Poll) -> io::Result<bool> {
        let writing = self.bus.wants_write();
        self.bus.flush()?;

        for message in self.bus.poll_read()? {
            if message.reply_serial == Some(self.serial) {
                if message.kind == Kind::Error {
                    return Err(io::Error::other(message.error_name.unwrap_or_default()));
                }

                return Ok(true);
            }
        }

        if writing != self.bus.wants_write() {
            poll.interest(
                self.bus.as_fd(),
                SUSPEND_TOKEN,
                true,
                self.bus.wants_write(),
            )?;
        }

        Ok(false)
    }
}

impl State {
    pub(super) fn request_suspend(&mut self) {
        if self.idle.suspend_enabled
            && self.idle.suspend.is_none()
            && self.programs.lock_watcher_running()
        {
            match Suspend::request(&self.dma_poll) {
                Ok(suspend) => self.idle.suspend = Some(suspend),
                Err(error) => eprintln!("idle suspend: {error}"),
            }
        }
    }

    pub(crate) fn suspend_ready(&mut self) {
        let Some(mut suspend) = self.idle.suspend.take() else {
            return;
        };

        match suspend.ready(&self.dma_poll) {
            Ok(false) => self.idle.suspend = Some(suspend),
            Ok(true) => {}
            Err(error) => eprintln!("idle suspend: {error}"),
        }
    }
}
