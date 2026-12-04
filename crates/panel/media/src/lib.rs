//! Event-driven panel services. Read snapshots after a matching change or local command.
//! Watch the descriptors returned by `Media::fds` and pass ready descriptors to
//! `Media::dispatch`. Arm the panel timer for `Notifications::deadline`, then call
//! `Media::expire`. Player progress can be sampled at render time with `Player::position_us`.
#![forbid(unsafe_code)]
mod audio;
mod image;
mod mpris;
mod notifications;
mod player;
pub use audio::{Audio, AudioCommand, Endpoint};
pub use image::Image;
pub use mpris::{Players, Transport};
pub use notifications::{Action, HISTORY_LIMIT, Notification, Notifications};
use notifications::{CloseReason, NO_REPLY_EXPECTED_FLAG};
pub use player::{Playback, Player};
use shared_dbus::{Connection, Kind, Message, Type, Value};
use std::io;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, RawFd};
use std::path::Path;
use std::time::Instant;

const BUS_NAME: &str = "org.freedesktop.DBus";
const ERROR_UNKNOWN_INTERFACE: &str = "org.freedesktop.DBus.Error.UnknownInterface";

/// `RequestName` replies that mean this process owns the name: primary owner, already owner.
const REQUEST_NAME_OWNER_REPLIES: [u32; 2] = [1, 4];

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
    pub writable_interest: bool,
}

/// Panel-owned service sockets and their snapshots. Dispatch from the panel event loop.
pub struct Media {
    bus: Option<Connection>,
    /// Serial of the pending `RequestName` call for the notification name.
    name_request: Option<u32>,
    notifications: Notifications,
    players: Players,
    pulse: Option<audio::Client>,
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
        Self::connect(
            std::env::var("DBUS_SESSION_BUS_ADDRESS").ok().as_deref(),
            audio::path().as_deref(),
        )
    }

    /// Omit either endpoint to disable that service.
    pub fn connect(address: Option<&str>, pulse_path: Option<&Path>) -> Self {
        let mut players = Players::default();
        let session = address.and_then(|address| {
            let mut bus = Connection::connect(address).ok()?;
            let name_request = bus.request_name(notifications::NAME, 0).ok()?;
            players.start(&mut bus).ok()?;
            Some((bus, name_request))
        });
        let (bus, name_request) = session.unzip();

        Self {
            bus,
            name_request,
            notifications: Notifications::default(),
            players,
            pulse: pulse_path.and_then(|path| audio::Client::connect(path).ok()),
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
            .chain(self.pulse.iter().map(|pulse| Interest {
                fd: pulse.fd(),
                writable_interest: pulse.wants_write(),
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
            .map(|pulse| &pulse.snapshot)
            .unwrap_or(&self.unavailable)
    }

    /// Handles the ready descriptor. Drops a failed connection and reports its change.
    pub fn dispatch(&mut self, fd: RawFd) -> Vec<Change> {
        let mut changes = vec![];

        if let Some(bus) = &self.bus
            && bus.as_fd().as_raw_fd() == fd
        {
            if self.dispatch_bus(&mut changes).is_err() {
                self.drop_bus();
                changes.extend([Change::Notifications, Change::Players]);
            }
        } else if let Some(pulse) = &mut self.pulse
            && pulse.fd().as_raw_fd() == fd
        {
            match pulse.dispatch() {
                Ok(false) => {}
                Ok(true) => changes.push(Change::Audio),
                Err(_) => {
                    self.pulse = None;
                    changes.push(Change::Audio);
                }
            }
        }

        changes
    }

    /// Forgets the bus, its players, and closes every notification.
    fn drop_bus(&mut self) {
        self.bus = None;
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

        for msg in bus.poll_read()? {
            let from_bus = msg.sender.as_deref() == Some(BUS_NAME);

            if self.name_request.is_some() && self.name_request == msg.reply_serial && from_bus {
                self.name_request = None;
                self.notifications.available = matches!(
                    msg.body.as_slice(),
                    [Value::U32(reply)] if REQUEST_NAME_OWNER_REPLIES.contains(reply)
                );
                changes.push(Change::Notifications);
            } else if msg.kind == Kind::Signal
                && from_bus
                && msg.interface.as_deref() == Some(BUS_NAME)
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
            } else if self.players.handle(bus, &msg)? {
                changes.push(Change::Players);
            }
        }

        Ok(())
    }

    pub fn set_dnd(&mut self, enabled: bool) {
        self.notifications.dnd = enabled;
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
                notification
                    .deadline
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
