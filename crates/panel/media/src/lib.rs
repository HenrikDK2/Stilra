//! Event-driven panel services. Read snapshots after a matching change or local command.
//! Watch the descriptors returned by `Media::fds` and pass ready descriptors to
//! `Media::dispatch`. Arm the panel timer for `Notifications::deadline`, then call
//! `Media::expire`. Player progress can be sampled at render time with `Player::position_us`.
#![forbid(unsafe_code)]
mod audio;
mod mpris;
mod notifications;
mod player;
pub use audio::{Audio, AudioCommand, Endpoint};
pub use mpris::{Players, Transport};
pub use notifications::{Action, HISTORY_LIMIT, Image, Notification, Notifications};
pub use player::{Playback, Player};
use shared_dbus::{Connection, Kind, Message, Type, Value};
use std::io;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, RawFd};
use std::path::Path;
use std::time::Instant;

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
    pub writable_interest: bool,
}

/// Panel-owned service sockets and their snapshots. Dispatch from the panel event loop.
pub struct Media {
    bus: Option<Connection>,
    name_request: Option<u32>,
    notifications: Notifications,
    players: Players,
    pulse: Option<audio::Client>,
    unavailable: Audio,
}

fn strings(values: &[&str]) -> Value {
    Value::Array(
        Type::Basic('s'),
        values.iter().map(|s| Value::String((*s).into())).collect(),
    )
}

impl Media {
    pub fn new() -> Self {
        Self::connect(
            std::env::var("DBUS_SESSION_BUS_ADDRESS").ok().as_deref(),
            audio::path().as_deref(),
        )
    }

    /// Omit either endpoint to disable that service.
    pub fn connect(address: Option<&str>, pulse_path: Option<&Path>) -> Self {
        let mut players = Players::default();
        let connection = address.and_then(|address| {
            let mut bus = Connection::connect(address).ok()?;
            let serial = bus.request_name(notifications::NAME, 0).ok()?;
            players.start(&mut bus).ok()?;
            Some((bus, serial))
        });
        let (bus, name_request) = connection.unzip();
        Self {
            bus,
            name_request,
            notifications: Notifications::default(),
            players,
            pulse: pulse_path.and_then(|p| audio::Client::connect(p).ok()),
            unavailable: Audio::default(),
        }
    }

    pub fn fds(&self) -> impl Iterator<Item = Interest<'_>> {
        self.bus
            .iter()
            .map(|bus| Interest {
                fd: bus.as_fd(),
                writable_interest: bus.wants_write(),
            })
            .chain(self.pulse.iter().map(|p| Interest {
                fd: p.fd(),
                writable_interest: p.wants_write(),
            }))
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
            .map(|p| &p.snapshot)
            .unwrap_or(&self.unavailable)
    }

    pub fn dispatch(&mut self, fd: RawFd) -> Vec<Change> {
        let mut changes = vec![];
        if let Some(bus) = &mut self.bus
            && bus.as_fd().as_raw_fd() == fd
        {
            if self.dispatch_bus(&mut changes).is_err() {
                self.bus = None;
                self.players = Players::default();
                self.notifications.available = false;
                for item in self
                    .notifications
                    .history()
                    .iter()
                    .map(|n| n.id)
                    .collect::<Vec<_>>()
                {
                    self.notifications.close(item, 4);
                }
                changes.extend([Change::Notifications, Change::Players])
            }
        } else if let Some(pulse) = &mut self.pulse
            && pulse.fd().as_raw_fd() == fd
        {
            match pulse.dispatch() {
                Ok(false) => {}
                Ok(true) => changes.push(Change::Audio),
                Err(_) => {
                    self.pulse = None;
                    changes.push(Change::Audio)
                }
            }
        }
        changes
    }

    fn dispatch_bus(&mut self, changes: &mut Vec<Change>) -> io::Result<()> {
        let bus = self.bus.as_mut().unwrap();
        bus.flush()?;
        for msg in bus.poll_read()? {
            if self.name_request.is_some()
                && self.name_request == msg.reply_serial
                && msg.sender.as_deref() == Some("org.freedesktop.DBus")
            {
                self.name_request = None;
                self.notifications.available = matches!(msg.body.as_slice(), [Value::U32(1 | 4)]);
                changes.push(Change::Notifications);
            } else if msg.kind == Kind::Signal
                && msg.sender.as_deref() == Some("org.freedesktop.DBus")
                && msg.interface.as_deref() == Some("org.freedesktop.DBus")
                && let [Value::String(name)] = msg.body.as_slice()
                && name == notifications::NAME
                && matches!(msg.member.as_deref(), Some("NameAcquired" | "NameLost"))
            {
                self.notifications.available = msg.member.as_deref() == Some("NameAcquired");
                changes.push(Change::Notifications);
            } else if self.notifications.available
                && msg.kind == Kind::Call
                && msg.path.as_deref() == Some(notifications::PATH)
            {
                if msg
                    .interface
                    .as_deref()
                    .is_none_or(|i| i == notifications::NAME)
                {
                    for response in self.notifications.handle(&msg, changes) {
                        bus.send(response)?;
                    }
                } else if msg.flags & 1 == 0 {
                    bus.send(msg.error(
                        "org.freedesktop.DBus.Error.UnknownInterface",
                        "Unknown interface",
                    ))?;
                }
            } else if self.players.handle(bus, &msg)? {
                changes.push(Change::Players)
            }
        }
        Ok(())
    }

    pub fn set_dnd(&mut self, enabled: bool) {
        self.notifications.dnd = enabled
    }

    pub fn transport(&mut self, cmd: Transport) -> io::Result<()> {
        self.players
            .command(self.bus.as_mut().ok_or(io::ErrorKind::NotConnected)?, cmd)
    }

    pub fn audio_command(&mut self, cmd: AudioCommand) -> io::Result<()> {
        self.pulse
            .as_mut()
            .ok_or(io::ErrorKind::NotConnected)?
            .command(cmd)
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
        let message = self.notifications.close(id, 2);
        self.send(message)
    }

    pub fn expire(&mut self, now: Instant) -> io::Result<Vec<Change>> {
        let ids = self
            .notifications
            .history()
            .iter()
            .filter(|n| n.deadline.is_some_and(|d| d <= now))
            .map(|n| n.id)
            .collect::<Vec<_>>();
        let mut changes = vec![];
        if !ids.is_empty() {
            changes.push(Change::Notifications)
        }
        for id in ids {
            let message = self.notifications.close(id, 1);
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
