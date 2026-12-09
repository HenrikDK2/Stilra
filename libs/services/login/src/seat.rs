//! Device control for a compositor running inside a local logind session.
use crate::{MANAGER, MANAGER_PATH, SERVICE, SESSION};
use std::{
    collections::VecDeque,
    io,
    os::fd::{AsFd, BorrowedFd, OwnedFd},
};

use stilra_dbus::{Connection, Kind, Message, Value};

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
    timeout_ns: u64,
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
            timeout_ns: 5_000_000_000,
        };

        let reply = seat.request(stilra_dbus::Proxy::new(MANAGER_PATH, MANAGER).call(
            SERVICE,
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
        let session = stilra_dbus::Proxy::new(&seat.path, SESSION);
        let signals = session.signal_match(None, Some(&seat.owner))?;
        let property = session.get(&seat.owner, "Seat");
        let owner = stilra_dbus::owner_changed_rule(&seat.owner);
        seat.request(signals)?;
        seat.request(Message::bus("AddMatch", vec![Value::String(owner)]))?;
        let property = seat.request(property)?;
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

    /// Bounds every later logind call; callers on a latency-sensitive loop use a short value.
    pub fn set_timeout(&mut self, nanos: u64) {
        self.timeout_ns = nanos;
    }

    fn request(&mut self, message: Message) -> io::Result<Message> {
        let reply =
            stilra_dbus::wait_reply(&mut self.bus, message, self.timeout_ns, |serial, messages| {
                let mut answer = None;

                for message in messages {
                    if message.reply_serial == Some(serial) {
                        answer = Some(message);
                    } else if message.kind == Kind::Signal {
                        self.queued.push_back(message);
                    }
                }

                answer
            })?;

        if reply.kind == Kind::Error {
            let name = reply.error_name.unwrap_or_default();

            let kind = match name.as_str() {
                "System.Error.ENODEV" | "org.freedesktop.login1.DeviceNotTaken" => {
                    io::ErrorKind::NotFound
                }
                _ => io::ErrorKind::Other,
            };

            return Err(io::Error::new(kind, name));
        }

        Ok(reply)
    }

    fn call(&mut self, member: &str, body: Vec<Value>) -> io::Result<Message> {
        self.request(stilra_dbus::Proxy::new(&self.path, SESSION).call(&self.owner, member, body))
    }

    pub fn take(&mut self, device: DeviceId) -> io::Result<OwnedFd> {
        if let Some(fd) = self.take_input_or_active_device(device)? {
            return Ok(fd);
        }

        self.release(device)?;

        Err(io::Error::other("logind device paused"))
    }

    /// Retains a paused lease until ResumeDevice supplies an active descriptor.
    pub fn take_input_or_active_device(&mut self, device: DeviceId) -> io::Result<Option<OwnedFd>> {
        let reply = self.call("TakeDevice", device.args())?;
        let [Value::Fd(index), Value::Bool(paused)] = reply.body.as_slice() else {
            self.release(device)?;
            return Err(io::Error::other("invalid logind device reply"));
        };

        if *paused {
            return Ok(None);
        }

        let descriptor = reply
            .fds
            .get(*index as usize)
            .ok_or_else(|| io::Error::other("missing device fd"))
            .and_then(|fd| fd.try_clone());

        if descriptor.is_err() {
            self.release(device)?;
        }

        descriptor.map(Some)
    }

    pub fn release(&mut self, device: DeviceId) -> io::Result<()> {
        self.call("ReleaseDevice", device.args()).map(drop)
    }

    /// Wait for logind to release session control and all remaining device leases.
    pub fn release_control(mut self) -> io::Result<()> {
        self.call("ReleaseControl", Vec::new()).map(drop)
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
        self.request(
            stilra_dbus::Proxy::new(&self.seat_path, "org.freedesktop.login1.Seat").call(
                &self.owner,
                "SwitchTo",
                vec![Value::U32(number)],
            ),
        )
        .map(drop)
    }
}
