//! Event-driven panel services. Read snapshots after a matching change or local command.
//! Watch the descriptors returned by `Media::fds` and pass ready descriptors to
//! `Media::dispatch`. Arm the panel timer for `Notifications::deadline`, then call
//! `Media::expire`. Player progress can be sampled at render time with `Player::position_us`.
#![forbid(unsafe_code)]
mod image;
mod notifications;
mod players;
pub use image::Image;
pub use notifications::{Action, HISTORY_LIMIT, Notification, Notifications};
use notifications::{CloseReason, NO_REPLY_EXPECTED_FLAG};
pub use players::Players;
use std::io;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, RawFd};
use std::path::Path;
use std::time::Instant;
use stilra_dbus::{
    BusEndpoint, Connection, Kind, Message, OwnedName, Ownership, ServiceBus, Type, Value, own_name,
};

pub use stilra_mpris::{Playback, Player, Transport};
pub use stilra_pulse::{Audio, AudioCommand, Endpoint, VolumeRounding, volume_percent, volume_raw};

const ERROR_UNKNOWN_INTERFACE: &str = "org.freedesktop.DBus.Error.UnknownInterface";

/// What changed during dispatch; re-read the matching snapshot.
#[derive(Debug, PartialEq, Eq)]
pub enum Change {
    Notifications,
    Popup(u32),
    Players,
    Audio,
}

/// Watch each fd for reads. Also watch writes while writable_interest is true.
/// Reconcile interests after dispatch and commands.
pub struct Interest<'a> {
    pub fd: BorrowedFd<'a>,
    /// Identity of the open file description, even after descriptor reuse.
    pub key: u32,
    pub writable_interest: bool,
}

/// Panel-owned service sockets and their snapshots. Dispatch from the panel event loop.
pub struct Media {
    bus: Option<Connection>,
    endpoint: Option<BusEndpoint>,
    bus_key: u32,
    /// The notification service name; owning it makes the panel the notification daemon.
    name: Option<OwnedName>,
    notifications: Notifications,
    players: Players,
    pulse: Option<stilra_pulse::Link>,
    /// Empty snapshot served while the Pulse socket is down.
    unavailable: Audio,
}

/// Builds a D-Bus `as` array.
fn strings(values: &[&str]) -> Value {
    Value::Array(
        Type::Basic('s'),
        values.iter().map(|s| Value::String((*s).into())).collect(),
    )
}

impl Media {
    pub fn new() -> Self {
        let mut endpoint = BusEndpoint::new(ServiceBus::Session).ok();
        let bus = endpoint
            .as_mut()
            .and_then(|endpoint| endpoint.connect().or_else(|_| endpoint.recover()).ok());
        let mut media = Self::with_bus(bus, stilra_pulse::path().as_deref());
        media.endpoint = endpoint;

        media
    }

    /// Omit either endpoint to disable that service.
    pub fn connect(address: Option<&str>, pulse_path: Option<&Path>) -> Self {
        let bus = address.and_then(|address| Connection::connect(address).ok());
        Self::with_bus(bus, pulse_path)
    }

    fn with_bus(bus: Option<Connection>, pulse_path: Option<&Path>) -> Self {
        let mut media = Self {
            bus: None,
            endpoint: None,
            bus_key: 1 << 28,
            name: None,
            notifications: Notifications::default(),
            players: Players::default(),
            pulse: None,
            unavailable: Audio::default(),
        };

        if let Some(bus) = bus {
            let _ = media.attach_bus(bus);
        }

        media.pulse = pulse_path.map(stilra_pulse::Link::new);

        media
    }

    fn attach_bus(&mut self, mut bus: Connection) -> io::Result<()> {
        let name = own_name(&mut bus, notifications::NAME, 0)?;
        self.players = Players::attach(&mut bus)?;
        self.name = Some(name);
        self.bus = Some(bus);
        self.bus_key = (1 << 28) | ((self.bus_key + 1) & ((1 << 28) - 1));

        Ok(())
    }

    pub fn fds(&self) -> impl Iterator<Item = Interest<'_>> {
        self.bus
            .iter()
            .map(|bus| Interest {
                fd: bus.as_fd(),
                key: self.bus_key,
                writable_interest: bus.wants_write(),
            })
            .chain(self.pulse.iter().flat_map(|pulse| {
                pulse
                    .fds()
                    .enumerate()
                    .map(|(index, (fd, writable_interest))| {
                        let client = index == 0 && pulse.client.is_some();

                        Interest {
                            fd,
                            key: if client {
                                pulse.generation().max(1)
                            } else {
                                u32::MAX
                            },
                            writable_interest,
                        }
                    })
            }))
            .chain(
                self.endpoint
                    .iter()
                    .flat_map(BusEndpoint::watches)
                    .enumerate()
                    .map(|(index, fd)| Interest {
                        fd,
                        key: (1 << 29) | index as u32,
                        writable_interest: false,
                    }),
            )
    }

    pub fn notifications(&self) -> &Notifications {
        &self.notifications
    }

    pub fn players(&self) -> &Players {
        &self.players
    }

    pub fn audio(&self) -> &Audio {
        self.pulse
            .as_ref()
            .and_then(stilra_pulse::Link::current)
            .unwrap_or(&self.unavailable)
    }

    /// Handles the ready descriptor. A failed Pulse connection is dropped and reconnected when
    /// its socket reappears.
    pub fn dispatch(&mut self, fd: RawFd) -> Vec<Change> {
        let mut changes = vec![];

        if let Some(bus) = &self.bus
            && bus.as_fd().as_raw_fd() == fd
        {
            if self.dispatch_bus(&mut changes).is_err() {
                self.drop_bus();
                changes.extend([Change::Notifications, Change::Players]);

                if let Some(endpoint) = &mut self.endpoint
                    && let Ok(bus) = endpoint.recover()
                {
                    let _ = self.attach_bus(bus);
                }
            }
        } else if let Some(endpoint) = &mut self.endpoint
            && endpoint.watches().any(|watch| watch.as_raw_fd() == fd)
        {
            if let Some(bus) = endpoint.ready() {
                let _ = self.attach_bus(bus);
            }
        } else if let Some(pulse) = &mut self.pulse
            && pulse.dispatch(fd)
        {
            changes.push(Change::Audio);
        }

        changes
    }

    /// Forgets the bus, its players, and closes every notification.
    fn drop_bus(&mut self) {
        self.bus = None;
        self.name = None;
        self.players = Players::default();
        self.notifications.available = false;

        let ids: Vec<u32> = self
            .notifications
            .history()
            .iter()
            .map(|notification| notification.id)
            .collect();

        for id in ids {
            self.notifications.close(id, CloseReason::Undefined);
        }
    }

    fn dispatch_bus(&mut self, changes: &mut Vec<Change>) -> io::Result<()> {
        let bus = self.bus.as_mut().unwrap();
        bus.flush()?;

        for mut msg in bus.poll_read()? {
            if let Some(ownership) = self.name.as_mut().and_then(|name| name.handle(&msg)) {
                self.notifications.available = ownership == Ownership::Acquired;
                changes.push(Change::Notifications);
            } else if self.notifications.available
                && msg.kind == Kind::Call
                && msg.path.as_deref() == Some(notifications::PATH)
            {
                let targets_notifications = msg
                    .interface
                    .as_deref()
                    .is_none_or(|interface| interface == notifications::NAME);

                if targets_notifications {
                    for response in self.notifications.handle(&msg, changes) {
                        bus.send(response)?;
                    }
                } else if msg.flags & NO_REPLY_EXPECTED_FLAG == 0 {
                    let error = msg.error(ERROR_UNKNOWN_INTERFACE, "Unknown interface");
                    bus.send(error)?;
                }
            } else if self.players.dispatch(bus, &mut msg)? {
                changes.push(Change::Players);
            }
        }

        Ok(())
    }

    pub fn set_dnd(&mut self, enabled: bool) {
        self.notifications.dnd = enabled;
    }

    pub fn hold_toasts(&mut self, held: bool, now: Instant) {
        self.notifications.hold_toasts(held, now);
    }

    pub fn transport(&mut self, command: Transport) -> io::Result<()> {
        self.players.command(
            self.bus.as_mut().ok_or(io::ErrorKind::NotConnected)?,
            command,
        )
    }

    pub fn audio_command(&mut self, command: AudioCommand) -> io::Result<()> {
        self.pulse
            .as_mut()
            .ok_or(io::ErrorKind::NotConnected)?
            .command(command)
    }

    fn send(&mut self, messages: impl IntoIterator<Item = Message>) -> io::Result<()> {
        for message in messages {
            self.bus
                .as_mut()
                .ok_or(io::ErrorKind::NotConnected)?
                .send(message)?;
        }

        Ok(())
    }

    pub fn invoke(&mut self, id: u32, key: &str) -> io::Result<()> {
        let messages = self.notifications.action(id, key, None);
        self.send(messages)
    }

    pub fn reply(&mut self, id: u32, text: &str) -> io::Result<()> {
        let messages = self.notifications.action(id, "inline-reply", Some(text));
        self.send(messages)
    }

    pub fn dismiss(&mut self, id: u32) -> io::Result<()> {
        let message = self.notifications.close(id, CloseReason::Dismissed);
        self.send(message)
    }

    /// Closes notifications whose deadline passed and returns the resulting changes.
    pub fn expire(&mut self, now: Instant) -> io::Result<Vec<Change>> {
        let expired_ids = self
            .notifications
            .history()
            .iter()
            .filter(|notification| {
                self.notifications
                    .running_deadline(notification)
                    .is_some_and(|deadline| deadline <= now)
            })
            .map(|notification| notification.id)
            .collect::<Vec<_>>();

        let mut changes = vec![];

        if !expired_ids.is_empty() {
            changes.push(Change::Notifications);
        }

        for id in expired_ids {
            let message = self.notifications.close(id, CloseReason::Expired);
            self.send(message)?;
        }

        Ok(changes)
    }
}

impl Default for Media {
    fn default() -> Self {
        Self::new()
    }
}
