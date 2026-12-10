//! A blocking bus peer: waits on readiness only, keeps unmatched messages for later.

use std::collections::VecDeque;
use std::io::{Error, ErrorKind, Result};
use std::os::fd::{AsFd, BorrowedFd};
use std::time::Duration;
use stilra_dbus::{Connection, DO_NOT_QUEUE, Kind, Message, Value};
use stilra_sys::event::{Poll, Timer};

/// How long a blocking receive waits before the fake declares the peer under test hung.
pub const TIMEOUT: Duration = Duration::from_secs(10);

const BUS: u64 = 1;
const EXTRA: u64 = 2;
const CLOCK: u64 = 3;

/// What ended one wait.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Woke {
    Bus,
    Extra,
    Timeout,
}

pub struct Peer {
    pub bus: Connection,
    pub unique: String,
    pending: VecDeque<Message>,
}

impl Peer {
    /// Connect with descriptor passing and finish the `Hello` handshake.
    pub fn connect(address: &str) -> Result<Self> {
        let mut peer = Self {
            bus: Connection::connect_with_fds(address)?,
            unique: String::new(),
            pending: VecDeque::new(),
        };

        // The Hello call always has serial 1.
        let hello = peer.reply_to(1)?;

        match hello.body.as_slice() {
            [Value::String(name)] => peer.unique = name.clone(),
            body => return Err(failed(format!("unexpected Hello reply {body:?}"))),
        }

        Ok(peer)
    }

    /// Own `name` without queueing; fails when another peer holds it.
    pub fn claim(&mut self, name: &str) -> Result<()> {
        let serial = self.bus.request_name(name, DO_NOT_QUEUE)?;

        match self.reply_to(serial)?.body.as_slice() {
            [Value::U32(1)] => Ok(()),
            body => Err(failed(format!("name {name} not granted: {body:?}"))),
        }
    }

    /// Give a name back, as a service that restarts does.
    pub fn release(&mut self, name: &str) -> Result<()> {
        let call = Message::bus("ReleaseName", vec![Value::String(name.into())]);
        let serial = self.bus.send(call)?;

        self.reply_to(serial).map(drop)
    }

    pub fn send(&mut self, message: Message) -> Result<u32> {
        self.bus.send(message)
    }

    /// Block until a message accepted by `matches` arrives.
    pub fn receive(&mut self, matches: impl Fn(&Message) -> bool) -> Result<Message> {
        loop {
            if let Some(index) = self.pending.iter().position(&matches) {
                return Ok(self.pending.remove(index).expect("index found above"));
            }

            if self.wait(None, Some(TIMEOUT))? == Woke::Timeout {
                return Err(Error::new(ErrorKind::TimedOut, "no matching bus message"));
            }
        }
    }

    /// The next method call to `member`.
    pub fn call_from(&mut self, member: &str) -> Result<Message> {
        self.receive(|message| {
            message.kind == Kind::Call && message.member.as_deref() == Some(member)
        })
    }

    /// The method return or error answering `serial`.
    pub fn reply_to(&mut self, serial: u32) -> Result<Message> {
        self.receive(|message| message.reply_serial == Some(serial))
    }

    /// Whether an answer to `serial` has already arrived (and is still unclaimed).
    pub fn has_reply_for(&self, serial: u32) -> bool {
        self.pending
            .iter()
            .any(|message| message.reply_serial == Some(serial))
    }

    /// Next message already read, without blocking.
    pub fn take_pending(&mut self) -> Option<Message> {
        self.pending.pop_front()
    }

    /// Block for bus input (queued into pending), `extra` readability or the timeout.
    pub fn wait(&mut self, extra: Option<BorrowedFd>, timeout: Option<Duration>) -> Result<Woke> {
        self.bus.flush()?;
        let poll = Poll::new()?;
        let timer = Timer::new()?;
        poll.watch(self.bus.as_fd(), BUS)?;

        if let Some(extra) = extra {
            poll.watch(extra, EXTRA)?;
        }

        if let Some(timeout) = timeout {
            timer.set(u64::try_from(timeout.as_nanos()).unwrap_or(u64::MAX))?;
            timer.watch(&poll, CLOCK)?;
        }

        match poll.wait()? {
            BUS => {
                self.pending.extend(self.bus.poll_read()?);
                Ok(Woke::Bus)
            }
            EXTRA => Ok(Woke::Extra),
            _ => Ok(Woke::Timeout),
        }
    }
}

pub fn failed(text: impl Into<String>) -> Error {
    Error::other(text.into())
}
