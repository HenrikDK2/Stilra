//! Device control for a compositor running inside a local logind session.
use crate::{MANAGER, MANAGER_PATH, SERVICE, SESSION};
use std::{
    collections::VecDeque,
    io,
    os::fd::{AsFd, BorrowedFd, OwnedFd},
};

use stilra_dbus::{Connection, Kind, Message, Value};
use stilra_sys::event::{Poll, Timer};

/// Logind's device number, from the device node's st_rdev.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct DeviceId(pub u32, pub u32);

impl From<u64> for DeviceId {
    fn from(device: u64) -> Self {
        Self(
            ((device >> 8 & 0xfff) | (device >> 32 & 0xfffff000)) as u32,
            ((device & 0xff) | (device >> 12 & 0xffffff00)) as u32,
        )
    }
}

impl DeviceId {
    fn args(self) -> Vec<Value> {
        vec![Value::U32(self.0), Value::U32(self.1)]
    }
}

/// A lease changed on the seat. Resume supplies the replacement descriptor.
pub enum DeviceEvent {
    Pause(DeviceId, String),
    Resume(DeviceId, OwnedFd),
}

/// Owns the session control connection. Logind releases all leases on disconnect.
/// Both login sessions and greeters resolve their seat from the calling PID.
///
/// ```no_run
/// use stilra_login::{DeviceId, Seat};
/// # fn example(number: u64) -> std::io::Result<()> {
/// let mut seat = Seat::acquire()?;
/// let fd = seat.take(DeviceId::from(number))?;
/// # Ok(())
/// # }
/// ```
pub struct Seat {
    bus: Connection,
    path: String,
    owner: String,
    seat_path: String,
    queued: VecDeque<Message>,
}

impl AsFd for Seat {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.bus.as_fd()
    }
}

impl Seat {
    pub fn acquire() -> io::Result<Self> {
        let mut seat = Self {
            bus: Connection::system_with_fds()?,
            path: String::new(),
            owner: String::new(),
            seat_path: String::new(),
            queued: VecDeque::new(),
        };

        let reply = seat.request(Message::call(
            SERVICE,
            MANAGER_PATH,
            MANAGER,
            "GetSessionByPID",
            vec![Value::U32(std::process::id())],
        ))?;
        let [Value::Path(path)] = reply.body.as_slice() else {
            return Err(io::Error::other("logind returned no session"));
        };

        seat.path = path.clone();
        seat.owner = reply
            .sender
            .ok_or_else(|| io::Error::other("missing logind owner"))?;
        let rule = format!(
            "type='signal',sender='{}',path='{}',interface='{SESSION}'",
            seat.owner, seat.path
        );
        seat.request(Message::bus("AddMatch", vec![Value::String(rule)]))?;
        let rule = format!(
            "type='signal',sender='org.freedesktop.DBus',member='NameOwnerChanged',arg0='{}'",
            seat.owner
        );
        seat.request(Message::bus("AddMatch", vec![Value::String(rule)]))?;
        let property = seat.request(Message::call(
            &seat.owner,
            &seat.path,
            "org.freedesktop.DBus.Properties",
            "Get",
            vec![Value::String(SESSION.into()), Value::String("Seat".into())],
        ))?;
        let [Value::Variant(value)] = property.body.as_slice() else {
            return Err(io::Error::other("missing session seat"));
        };

        let Value::Struct(fields) = value.as_ref() else {
            return Err(io::Error::other("invalid session seat"));
        };

        let [Value::String(id), Value::Path(path)] = fields.as_slice() else {
            return Err(io::Error::other("invalid seat path"));
        };

        if id.is_empty() || path == "/" {
            return Err(io::Error::other("session has no local seat"));
        }

        seat.seat_path.clone_from(path);
        seat.call("TakeControl", vec![Value::Bool(false)])?;

        Ok(seat)
    }

    fn request(&mut self, message: Message) -> io::Result<Message> {
        let serial = self.bus.send(message)?;
        let poll = Poll::new()?;
        let timer = Timer::new()?;
        timer.set(5_000_000_000)?;
        poll.watch(timer.as_fd(), 2)?;

        loop {
            self.bus.flush()?;
            let mut answer = None;

            for message in self.bus.poll_read()? {
                if message.reply_serial == Some(serial) {
                    answer = Some(message);
                } else if message.kind == Kind::Signal {
                    self.queued.push_back(message);
                }
            }

            if let Some(reply) = answer {
                if reply.kind == Kind::Error {
                    return Err(io::Error::other(reply.error_name.unwrap_or_default()));
                }

                return Ok(reply);
            }

            poll.watch_service(self.as_fd(), 1, true, self.bus.wants_write(), false)?;

            if poll.wait()? == 2 {
                return Err(io::ErrorKind::TimedOut.into());
            }
        }
    }

    fn call(&mut self, member: &str, body: Vec<Value>) -> io::Result<Message> {
        self.request(Message::call(
            &self.owner,
            &self.path,
            SESSION,
            member,
            body,
        ))
    }

    pub fn take(&mut self, device: DeviceId) -> io::Result<OwnedFd> {
        let reply = self.call("TakeDevice", device.args())?;
        let [Value::Fd(index), Value::Bool(false)] = reply.body.as_slice() else {
            self.release(device)?;
            return Err(io::Error::other("logind device unavailable or paused"));
        };

        reply
            .fds
            .get(*index as usize)
            .ok_or_else(|| io::Error::other("missing device fd"))?
            .try_clone()
    }

    pub fn release(&mut self, device: DeviceId) -> io::Result<()> {
        self.call("ReleaseDevice", device.args()).map(drop)
    }

    pub fn paused(&mut self, device: DeviceId) -> io::Result<()> {
        self.call("PauseDeviceComplete", device.args()).map(drop)
    }

    pub fn events(&mut self) -> io::Result<Vec<DeviceEvent>> {
        self.queued.extend(self.bus.poll_read()?);
        let mut events = Vec::new();

        for message in self.queued.drain(..) {
            if message.sender.as_deref() == Some("org.freedesktop.DBus")
                && message.member.as_deref() == Some("NameOwnerChanged")
            {
                return Err(io::Error::other("logind disconnected"));
            }

            if message.sender.as_deref() != Some(&self.owner)
                || message.path.as_deref() != Some(&self.path)
                || message.interface.as_deref() != Some(SESSION)
            {
                continue;
            }

            match (message.member.as_deref(), message.body.as_slice()) {
                (Some("PauseDevice"), [Value::U32(a), Value::U32(b), Value::String(kind)]) => {
                    events.push(DeviceEvent::Pause(DeviceId(*a, *b), kind.clone()))
                }
                (Some("ResumeDevice"), [Value::U32(a), Value::U32(b), Value::Fd(index)]) => events
                    .push(DeviceEvent::Resume(
                        DeviceId(*a, *b),
                        message
                            .fds
                            .get(*index as usize)
                            .ok_or_else(|| io::Error::other("missing resume fd"))?
                            .try_clone()?,
                    )),
                _ => {}
            }
        }

        Ok(events)
    }

    pub fn has_events(&self) -> bool {
        !self.queued.is_empty()
    }

    pub fn switch_vt(&mut self, number: u32) -> io::Result<()> {
        self.request(Message::call(
            &self.owner,
            &self.seat_path,
            "org.freedesktop.login1.Seat",
            "SwitchTo",
            vec![Value::U32(number)],
        ))
        .map(drop)
    }
}
