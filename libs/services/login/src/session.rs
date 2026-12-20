use crate::{MANAGER, MANAGER_PATH, SERVICE, SESSION, call::brightness};
use std::{io, os::fd::OwnedFd, sync::Arc};
use stilra_dbus::{
    Connection, Kind, Message, NameWatch, Value,
    object_manager::{MirrorBuilder, ObjectMirror},
};

const BROKER: &str = "org.freedesktop.DBus";

enum Owner {
    Properties(ObjectMirror),
    Signals(NameWatch),
}

enum Pending {
    Properties(String, String),
    Session,
    Brightness,
    Inhibit,
}

/// Updates that need caller policy, such as starting a lock screen.
///
/// ```text
/// let event = stilra_login::SessionEvent::PreparingForSleep(true);
/// assert!(matches!(event, stilra_login::SessionEvent::PreparingForSleep(true)));
/// ```
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SessionEvent {
    Changed,
    OwnerChanged,
    SessionChanged,
    BrightnessSet,
    BrightnessFailed,
    Lock,
    PreparingForSleep(bool),
    DelayChanged,
}

/// Track this process's session and issue commands on the caller's bus.
///
/// ```no_run
/// # fn main() -> std::io::Result<()> {
/// let mut bus = stilra_dbus::Connection::system()?;
/// let mut session = stilra_login::SessionControl::attach(&mut bus)?;
/// for mut message in bus.poll_read()? {
///     session.dispatch(&mut bus, &mut message)?;
/// }
/// if session.has_session() {
///     session.set_brightness(&mut bus, "panel", 40)?;
/// }
/// # Ok(())
/// # }
/// ```
pub struct SessionControl {
    owner: Owner,
    watch_lock: bool,
    sleep_delay: bool,
    pending: stilra_dbus::ReplyTracker<Pending>,
    session_query: Option<u32>,
    inhibit_query: Option<u32>,
    path: Option<String>,
    delay: Option<Arc<OwnedFd>>,
    last_error: Option<String>,
}

/// Configure the lock and sleep notifications for a session watcher.
///
/// ```no_run
/// # fn main() -> std::io::Result<()> {
/// let mut bus = stilra_dbus::Connection::system_with_fds()?;
/// let session = stilra_login::SessionControl::builder()
///     .watch_lock(true)
///     .sleep_delay(true)
///     .attach(&mut bus)?;
/// # Ok(())
/// # }
/// ```
#[derive(Default)]
pub struct SessionBuilder {
    watch_lock: bool,
    sleep_delay: bool,
}

impl SessionBuilder {
    /// Subscribe to Lock and PrepareForSleep. Use an FD-capable bus for delay.
    pub fn watch_lock(mut self, enabled: bool) -> Self {
        self.watch_lock = enabled;
        self
    }

    /// Hold a delay inhibitor until the caller confirms that locking is complete.
    pub fn sleep_delay(mut self, enabled: bool) -> Self {
        self.sleep_delay = enabled;
        self
    }

    pub fn attach(self, bus: &mut Connection) -> io::Result<SessionControl> {
        let watch_lock = self.watch_lock || self.sleep_delay;

        let owner = if watch_lock {
            let watch = NameWatch::name(bus, SERVICE)?;
            stilra_dbus::Proxy::new("", SESSION).watch_signal(bus, "Lock", Some(SERVICE))?;
            stilra_dbus::Proxy::new("", MANAGER).watch_signal(
                bus,
                "PrepareForSleep",
                Some(SERVICE),
            )?;
            Owner::Signals(watch)
        } else {
            Owner::Properties(MirrorBuilder::new(SERVICE).properties_only().start(bus)?)
        };

        Ok(SessionControl {
            owner,
            watch_lock,
            sleep_delay: self.sleep_delay,
            pending: stilra_dbus::ReplyTracker::default(),
            session_query: None,
            inhibit_query: None,
            path: None,
            delay: None,
            last_error: None,
        })
    }
}

impl SessionControl {
    pub fn attach(bus: &mut Connection) -> io::Result<Self> {
        Self::builder().attach(bus)
    }

    pub fn builder() -> SessionBuilder {
        SessionBuilder::default()
    }

    pub fn has_session(&self) -> bool {
        self.path.is_some()
    }

    pub fn brightness_pending(&self) -> bool {
        self.pending
            .values()
            .any(|p| matches!(p, Pending::Brightness))
    }

    pub fn set_brightness(
        &mut self,
        bus: &mut Connection,
        device: &str,
        raw: u32,
    ) -> io::Result<()> {
        let owner = self.owner().ok_or_else(unavailable)?;
        let path = self.path.as_deref().ok_or_else(unavailable)?;
        let call = brightness(owner, path, device, raw);
        self.pending.call(bus, call, Pending::Brightness)
    }

    pub fn release_delay(&mut self) {
        self.delay = None;
    }

    pub fn take_error(&mut self) -> Option<String> {
        self.last_error.take()
    }

    /// Apply a message in receive order and return any event for caller policy.
    pub fn dispatch(
        &mut self,
        bus: &mut Connection,
        message: &mut Message,
    ) -> io::Result<Option<SessionEvent>> {
        let owner_changed = match &mut self.owner {
            Owner::Signals(watch) => watch.handle(bus, message)?.is_some(),
            Owner::Properties(mirror) => {
                let generation = mirror.generation();
                let (handled, invalidated) = mirror.dispatch_invalidated(bus, message)?;
                let changed = mirror.generation() != generation;

                if handled && !changed {
                    for (path, interface) in invalidated {
                        self.get_properties(bus, path, interface)?;
                    }

                    return Ok(Some(SessionEvent::Changed));
                }

                changed
            }
        };

        if owner_changed {
            self.path = None;
            self.delay = None;
            self.pending.clear();
            self.session_query = None;
            self.inhibit_query = None;

            if let Some(owner) = self.owner() {
                let query = manager(
                    owner,
                    "GetSessionByPID",
                    vec![Value::U32(std::process::id())],
                );
                self.session_query = Some(bus.send(query)?);
                self.hold_delay(bus)?;
            }

            return Ok(Some(SessionEvent::OwnerChanged));
        }

        let from_owner = self
            .owner()
            .is_some_and(|owner| message.sender.as_deref() == Some(owner));
        match message.kind {
            Kind::Signal if self.watch_lock && from_owner => self.signal(bus, message),
            Kind::Return | Kind::Error if accepts_reply(message, from_owner) => {
                Ok(self.reply(message))
            }

            _ => Ok(None),
        }
    }

    fn signal(
        &mut self,
        bus: &mut Connection,
        message: &Message,
    ) -> io::Result<Option<SessionEvent>> {
        match (message.interface.as_deref(), message.member.as_deref()) {
            (Some(SESSION), Some("Lock")) if self.path.is_some() && self.path == message.path => {
                Ok(Some(SessionEvent::Lock))
            }
            (Some(MANAGER), Some("PrepareForSleep"))
                if message.path.as_deref() == Some(MANAGER_PATH) =>
            {
                let Some(Value::Bool(sleeping)) = message.body.first() else {
                    return Ok(None);
                };

                if !sleeping {
                    self.hold_delay(bus)?;
                }

                Ok(Some(SessionEvent::PreparingForSleep(*sleeping)))
            }

            _ => Ok(None),
        }
    }

    fn reply(&mut self, message: &mut Message) -> Option<SessionEvent> {
        let serial = message.reply_serial?;

        let pending = if self.session_query == Some(serial) {
            self.session_query = None;
            Pending::Session
        } else if self.inhibit_query == Some(serial) {
            self.inhibit_query = None;
            Pending::Inhibit
        } else {
            self.pending.take_awaiting(message)?
        };

        if message.kind == Kind::Error {
            self.last_error = message.error_name.take();
            return Some(if matches!(pending, Pending::Brightness) {
                SessionEvent::BrightnessFailed
            } else if matches!(pending, Pending::Inhibit) {
                SessionEvent::DelayChanged
            } else {
                SessionEvent::Changed
            });
        }

        if self.watch_lock && message.body.len() != 1 {
            return matches!(pending, Pending::Inhibit).then_some(SessionEvent::DelayChanged);
        }

        let event = match (pending, message.body.pop()) {
            (Pending::Session, Some(Value::Path(path))) => {
                self.path = Some(path);
                SessionEvent::SessionChanged
            }
            (Pending::Brightness, _) => SessionEvent::BrightnessSet,
            (Pending::Inhibit, value) => {
                if let Some(Value::Fd(index)) = value {
                    self.delay = message.fds.get(index as usize).cloned();
                }

                SessionEvent::DelayChanged
            }
            (Pending::Properties(path, interface), Some(value)) => {
                if let Owner::Properties(mirror) = &mut self.owner {
                    mirror.replace_properties(path, interface, value);
                }

                SessionEvent::Changed
            }
            _ => SessionEvent::Changed,
        };

        Some(event)
    }

    fn owner(&self) -> Option<&str> {
        match &self.owner {
            Owner::Signals(watch) => watch.owner(SERVICE),
            Owner::Properties(mirror) => mirror.owner(),
        }
    }

    fn hold_delay(&mut self, bus: &mut Connection) -> io::Result<()> {
        if self.sleep_delay && self.delay.is_none() && self.inhibit_query.is_none() {
            let body = ["sleep", "lock", "Lock the screen before suspend", "delay"]
                .map(|arg| Value::String(arg.into()))
                .to_vec();
            self.inhibit_query = Some(bus.send(manager(SERVICE, "Inhibit", body))?);
        }

        Ok(())
    }

    fn get_properties(
        &mut self,
        bus: &mut Connection,
        path: String,
        interface: String,
    ) -> io::Result<()> {
        let owner = self.owner().ok_or_else(unavailable)?;
        let message = stilra_dbus::Proxy::new(&path, &interface).get_all(owner);
        self.pending
            .call(bus, message, Pending::Properties(path, interface))
    }
}

fn manager(destination: &str, member: &str, body: Vec<Value>) -> Message {
    stilra_dbus::Proxy::new(MANAGER_PATH, MANAGER).call(destination, member, body)
}

fn accepts_reply(message: &Message, from_owner: bool) -> bool {
    from_owner || (message.kind == Kind::Error && message.sender.as_deref() == Some(BROKER))
}

fn unavailable() -> io::Error {
    io::Error::new(io::ErrorKind::NotConnected, "service unavailable")
}

impl stilra_dbus::Service for SessionControl {
    type Event = Option<SessionEvent>;

    fn attach_bus(bus: &mut Connection) -> io::Result<Self> {
        Self::attach(bus)
    }

    fn on_message(
        &mut self,
        bus: &mut Connection,
        message: &mut Message,
    ) -> io::Result<Self::Event> {
        self.dispatch(bus, message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn broker_error_is_accepted_regardless_of_watch_lock() {
        let error = Message {
            kind: Kind::Error,
            flags: 0,
            serial: 1,
            path: None,
            interface: None,
            member: None,
            error_name: Some("org.freedesktop.DBus.Error.AccessDenied".into()),
            reply_serial: Some(7),
            destination: None,
            sender: Some(BROKER.into()),
            body: Vec::new(),
            fds: Vec::new(),
        };

        assert!(accepts_reply(&error, false));

        let non_broker_return = Message {
            kind: Kind::Return,
            sender: Some(BROKER.into()),
            ..error
        };
        assert!(!accepts_reply(&non_broker_return, false));
        assert!(accepts_reply(&non_broker_return, true));
    }
}
