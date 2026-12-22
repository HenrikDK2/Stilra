//! Event-driven panel service snapshots, including the native notification history client.
#![forbid(unsafe_code)]
mod players;
pub use players::Players;
use std::io;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, RawFd};
use std::path::Path;
use stilra_dbus::{BusEndpoint, Connection, ServiceBus, Value};
pub use stilra_notifications::{Action, Notification, Notifications};

pub use stilra_mpris::{Playback, Player, TrackId, Transport};
pub use stilra_pulse::{Audio, AudioCommand, Endpoint, volume_raw};

/// What changed during dispatch; re-read the matching snapshot.
#[derive(Debug, PartialEq, Eq)]
pub enum Change {
    Notifications,
    Players,
    Audio,
    /// The server confirmed a requested change on the same default microphone.
    MicrophoneMute(bool),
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
    history: Option<stilra_notifications::Client>,
    empty_history: Notifications,
    players: Players,
    pulse: Option<stilra_pulse::Link>,
    pending_mute: Option<(u32, String, bool)>,
    /// Empty snapshot served while the Pulse socket is down.
    unavailable: Audio,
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
            history: None,
            empty_history: Notifications::default(),
            players: Players::default(),
            pulse: None,
            pending_mute: None,
            unavailable: Audio::default(),
        };

        if let Some(bus) = bus {
            let _ = media.attach_bus(bus);
        }

        media.pulse = pulse_path.map(stilra_pulse::Link::new);

        media
    }

    fn attach_bus(&mut self, mut bus: Connection) -> io::Result<()> {
        self.history = Some(stilra_notifications::Client::attach(&mut bus)?);
        self.players = Players::attach(&mut bus)?;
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
        self.history
            .as_ref()
            .map_or(&self.empty_history, stilra_notifications::Client::snapshot)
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
            if let Some(muted) = self.confirmed_mute() {
                changes.push(Change::MicrophoneMute(muted));
            }
        }

        changes
    }

    fn drop_bus(&mut self) {
        self.bus = None;
        self.history = None;
        self.players = Players::default();
    }

    fn dispatch_bus(&mut self, changes: &mut Vec<Change>) -> io::Result<()> {
        let Some(bus) = &mut self.bus else {
            return Ok(());
        };
        bus.flush()?;

        for mut message in bus.poll_read_packed()? {
            if let Some(history) = &mut self.history
                && history.dispatch(bus, &mut message)?
            {
                changes.push(Change::Notifications);
            }

            if self.players.dispatch(bus, &mut message)? {
                changes.push(Change::Players);
            }
        }

        Ok(())
    }

    /// Use normal daemon delivery so DND, lock-screen privacy and history apply.
    pub fn notify(&mut self, summary: &str, icon: &str) -> io::Result<()> {
        use stilra_dbus::{Message, Type};
        use stilra_notifications::NAME;
        let Some(bus) = self.bus.as_mut() else {
            return Ok(());
        };
        let mut call = Message::call(
            NAME,
            "/org/freedesktop/Notifications",
            NAME,
            "Notify",
            vec![
                Value::String("Network".into()),
                Value::U32(0),
                Value::String(icon.into()),
                Value::String(summary.into()),
                Value::String(String::new()),
                Value::Array(Type::Basic('s'), Vec::new()),
                Value::dict_sv([]),
                Value::I32(-1),
            ],
        );
        call.flags = 1; // NO_REPLY_EXPECTED
        bus.send(call).map(drop)
    }

    pub fn set_dnd(&mut self, enabled: bool) {
        let _ = self.history_command("SetDnd", vec![Value::Bool(enabled)]);
    }

    pub fn transport(&mut self, command: Transport) -> io::Result<()> {
        self.players.command(
            self.bus.as_mut().ok_or(io::ErrorKind::NotConnected)?,
            command,
        )
    }

    /// Only a user change of the default microphone needs a cue.
    pub fn mute_source(&mut self, index: u32, mute: bool, cue: bool) -> io::Result<()> {
        if cue
            && let Some(source) = self.audio().default_source()
            && source.index == index
            && source.muted != mute
        {
            let name = source.name.clone();
            let client = self
                .pulse
                .as_mut()
                .and_then(|link| link.client.as_mut())
                .ok_or(io::ErrorKind::NotConnected)?;
            client.confirm_source_mute(index, mute)?;
            self.pending_mute = Some((index, name, mute));
            return Ok(());
        }

        if self
            .pending_mute
            .as_ref()
            .is_some_and(|(id, _, _)| *id == index)
        {
            self.pending_mute = None;
        }
        self.audio_command(AudioCommand::SourceMute { index, mute })
    }

    fn confirmed_mute(&mut self) -> Option<bool> {
        let client = self.pulse.as_mut()?.client.as_mut();
        let Some(client) = client else {
            self.pending_mute = None;
            return None;
        };
        let result = client.take_source_mute_result();
        let (index, name, expected) = self.pending_mute.as_ref()?;
        let source = client.snapshot.default_source();
        if source.is_none_or(|input| input.index != *index || input.name != *name) {
            self.pending_mute = None;
            return None;
        }
        let muted = result?.ok();
        let changed = muted == Some(*expected) && muted == source.map(|input| input.muted);
        self.pending_mute = None;
        muted.filter(|_| changed)
    }

    pub fn audio_command(&mut self, command: AudioCommand) -> io::Result<()> {
        self.pulse
            .as_mut()
            .ok_or(io::ErrorKind::NotConnected)?
            .command(command)
    }

    fn history_command(&mut self, member: &str, body: Vec<Value>) -> io::Result<()> {
        if let (Some(history), Some(bus)) = (&mut self.history, &mut self.bus) {
            history.command(bus, member, body)?;
        }

        Ok(())
    }

    pub fn invoke(&mut self, id: u32, key: &str) -> io::Result<()> {
        self.history_command("Invoke", vec![Value::U32(id), Value::String(key.into())])
    }

    pub fn reply(&mut self, id: u32, text: &str) -> io::Result<()> {
        self.history_command("Reply", vec![Value::U32(id), Value::String(text.into())])
    }

    pub fn dismiss(&mut self, id: u32) -> io::Result<()> {
        self.history_command("Dismiss", vec![Value::U32(id)])
    }
}

impl Default for Media {
    fn default() -> Self {
        Self::new()
    }
}
