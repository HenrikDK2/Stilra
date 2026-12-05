use crate::{Connection, Message};
use std::{io, os::fd::AsFd};
use stilra_sys::event::{Poll, Timer};

/// Wait for a setup reply on a dedicated connection. The selector may keep
/// unsolicited messages to dispatch after startup.
pub fn wait_reply(
    bus: &mut Connection,
    request: Message,
    timeout_ns: u64,
    mut select: impl FnMut(u32, Vec<Message>) -> Option<Message>,
) -> io::Result<Message> {
    const BUS: u64 = 1;
    const TIMEOUT: u64 = 2;

    let serial = bus.send(request)?;
    let poll = Poll::new()?;
    let timer = Timer::registered(&poll, TIMEOUT)?;
    timer.set(timeout_ns)?;

    loop {
        bus.flush()?;

        if let Some(reply) = select(serial, bus.poll_read()?) {
            return Ok(reply);
        }

        poll.watch_service(bus.as_fd(), BUS, true, bus.wants_write(), false)?;

        if poll.wait()? == TIMEOUT {
            return Err(io::ErrorKind::TimedOut.into());
        }
    }
}
