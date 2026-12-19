//! MPRIS discovery, snapshots and playback commands on an application-owned session bus.
#![forbid(unsafe_code)]

mod player;
mod refresh;

pub use player::{Playback, Player, TrackId};
use std::collections::BTreeMap;
use std::io;
use stilra_dbus::{Connection, Kind, Message, NameWatch, OwnerChange, ReplyTracker, Value};

/// Bound aggregate player metadata, including pending property snapshots.
const MAX_PLAYERS: usize = 64;
const NAMESPACE: &str = "org.mpris.MediaPlayer2";
const PATH: &str = "/org/mpris/MediaPlayer2";
const INTERFACE: &str = "org.mpris.MediaPlayer2.Player";
const PLAYER: stilra_dbus::Proxy = stilra_dbus::Proxy::new(PATH, INTERFACE);
const APPLICATION: stilra_dbus::Proxy = stilra_dbus::Proxy::new(PATH, NAMESPACE);

/// A `GetAll` call on the owner of a player whose reply is still awaited, keyed by serial in
/// `Players::pending`.
struct Request {
    name: String,
    owner: String,
    application: bool,
}

/// A player whose properties must be fetched again.
struct Refetch {
    name: String,
    owner: String,
}

/// Player snapshots on a single session bus. Players appear after their first full snapshot.
///
/// Attach once per connection, feed it each message and drop it when the connection closes.
/// Use the same connection for dispatch and transport.
///
/// ```no_run
/// # fn main() -> std::io::Result<()> {
/// use stilra_dbus::Connection;
/// use stilra_mpris::{Players, Transport};
///
/// let mut bus = Connection::session()?;
/// let mut players = Players::attach(&mut bus)?;
/// // In the event loop, flush on write readiness and dispatch messages on read readiness.
/// for message in bus.poll_read()? {
///     players.dispatch(&mut bus, &message)?;
/// }
/// if let Some(player) = players.all().next() {
///     players.transport(&mut bus, &player.name, Transport::Next)?;
/// }
/// # Ok(())
/// # }
/// ```
#[derive(Default)]
pub struct Players {
    players: BTreeMap<String, Player>,
    pending: ReplyTracker<Request>,
    /// Who owns each player name; absent in the disconnected default snapshot.
    owners: Option<NameWatch>,
    artwork_filter: Option<fn(&str) -> bool>,
}

/// Playback control for a player selected by the application.
///
/// ```
/// use stilra_mpris::Transport;
///
/// let skip_button = Transport::Next;
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transport {
    PlayPause,
    Next,
    Previous,
    /// Absolute position in microseconds on the track shown when the gesture started.
    SetPosition(TrackId, i64),
}

/// Configures discovery before attaching to a session bus. All artwork URLs pass by default.
///
/// ```no_run
/// # fn main() -> std::io::Result<()> {
/// use stilra_dbus::Connection;
/// use stilra_mpris::Players;
///
/// let mut bus = Connection::session()?;
/// let players = Players::builder()
///     .artwork_filter(|url| url.starts_with("file://"))
///     .attach(&mut bus)?;
/// # Ok(())
/// # }
/// ```
#[derive(Default)]
pub struct PlayersBuilder {
    artwork_filter: Option<fn(&str) -> bool>,
}

impl PlayersBuilder {
    /// Keep artwork URLs that pass the predicate when metadata arrives.
    pub fn artwork_filter(mut self, filter: fn(&str) -> bool) -> Self {
        self.artwork_filter = Some(filter);
        self
    }

    /// Queue discovery on the application's session bus.
    pub fn attach(self, bus: &mut Connection) -> io::Result<Players> {
        PLAYER.watch_properties(bus)?;
        PLAYER.watch_signal(bus, "Seeked", None)?;

        Ok(Players {
            owners: Some(NameWatch::namespace(bus, NAMESPACE)?),
            artwork_filter: self.artwork_filter,
            ..Players::default()
        })
    }
}

impl Players {
    /// Configure discovery and snapshot options.
    pub fn builder() -> PlayersBuilder {
        PlayersBuilder::default()
    }

    /// Queue discovery with default options.
    pub fn attach(bus: &mut Connection) -> io::Result<Self> {
        Self::builder().attach(bus)
    }

    /// Players with a property snapshot, ordered by bus name.
    pub fn all(&self) -> impl Iterator<Item = &Player> {
        self.players.values().filter(|player| player.ready)
    }

    /// Queue a command for the current owner of a visible player, by its well-known bus name.
    pub fn transport(
        &self,
        bus: &mut Connection,
        name: &str,
        command: Transport,
    ) -> io::Result<()> {
        let player = self
            .players
            .get(name)
            .filter(|player| player.ready)
            .ok_or(io::ErrorKind::NotConnected)?;

        let call = player.command(command).ok_or(io::ErrorKind::Unsupported)?;
        bus.send(call)?;

        Ok(())
    }

    fn refresh(&mut self, bus: &mut Connection, name: &str, owner: &str) -> io::Result<()> {
        let Some(player) = self
            .players
            .get_mut(name)
            .filter(|player| player.owner == owner)
        else {
            return Ok(());
        };

        player.refresh.request(|| {
            self.pending
                .call_with(bus, PLAYER.get_all(owner), || Request {
                    name: name.into(),
                    owner: owner.into(),
                    application: false,
                })
        })
    }

    fn replace(&mut self, bus: &mut Connection, change: OwnerChange) -> io::Result<()> {
        let name = change.name;

        self.pending.retain(|request| request.name != name);
        self.players.remove(&name);

        // No owner means the player left the bus.
        if let Some(owner) = change.owner
            && self.players.len() < MAX_PLAYERS
        {
            let player = Player::new(name.clone(), owner.clone());
            self.players.insert(name.clone(), player);
            self.pending
                .call_with(bus, APPLICATION.get_all(&owner), || Request {
                    name: name.clone(),
                    owner: owner.clone(),
                    application: true,
                })?;
            self.refresh(bus, &name, &owner)?;
        }

        Ok(())
    }

    /// Returns whether a visible player changed.
    pub fn dispatch(&mut self, bus: &mut Connection, msg: &Message) -> io::Result<bool> {
        if let Some(owners) = &mut self.owners
            && let Some(change) = owners.handle(bus, msg)?
        {
            self.replace(bus, change)?;

            // A player that appears or leaves shows at once; the initial lookups wait for
            // their property snapshot.
            return Ok(msg.kind == Kind::Signal);
        }

        if let Some(request) = self
            .pending
            .take_from_owner(msg, |request| Some(request.owner.as_str()))
        {
            let (changed, refetch) = self.complete_snapshot(request, msg);

            if let Some(refetch) = refetch {
                self.refresh(bus, &refetch.name, &refetch.owner)?;
            }

            return Ok(changed);
        }

        self.handle_player_signal(bus, msg)
    }

    /// A `GetAll` reply; ignored when it does not come from the owner we asked.
    fn handle_snapshot(&mut self, request: Request, msg: &Message) -> bool {
        match msg.body.as_slice() {
            [props] if msg.sender.as_ref() == Some(&request.owner) => {
                self.apply_snapshot(request, props)
            }
            _ => false,
        }
    }

    /// Replaces the player with a fresh one built from a full property snapshot.
    /// Ignores snapshots from a previous owner.
    fn apply_snapshot(&mut self, request: Request, props: &Value) -> bool {
        let Some(player) = self.players.get_mut(&request.name) else {
            return false;
        };

        if player.owner != request.owner {
            return false;
        }

        if request.application {
            player.update_application(props);
            return player.ready;
        }

        let mut snapshot = Player::new(request.name, request.owner);
        snapshot.desktop_entry = player.desktop_entry.take();
        snapshot.update(props, self.artwork_filter);
        snapshot.retain_seek_target(player);
        snapshot.refresh = std::mem::take(&mut player.refresh);
        snapshot.ready = true;
        *player = snapshot;

        true
    }

    /// Applies `Seeked` and `PropertiesChanged` from the sender to its players.
    fn handle_player_signal(&mut self, bus: &mut Connection, msg: &Message) -> io::Result<bool> {
        let (changed, refetches) = self.apply_player_signal(msg);

        for refetch in refetches {
            self.refresh(bus, &refetch.name, &refetch.owner)?;
        }

        Ok(changed)
    }

    fn apply_player_signal(&mut self, msg: &Message) -> (bool, Vec<Refetch>) {
        let seek = PLAYER.signal(msg, "Seeked");
        let props = PLAYER.property_change(msg);

        if seek.is_none() && props.is_none() {
            return (false, Vec::new());
        }

        let mut refetches = vec![];
        let mut changed = false;

        for player in self
            .players
            .values_mut()
            .filter(|player| Some(&player.owner) == msg.sender.as_ref())
        {
            let refetch = if let Some([Value::I64(position_us)]) = seek {
                player.seek(*position_us);
                !player.ready
            } else if let Some((props, invalidated)) = props {
                let has_tracked_prop = stilra_dbus::DictSv::new(props).is_some_and(|dict| {
                    TRACKED_PROPERTIES.iter().any(|key| dict.get(key).is_some())
                });
                let has_tracked_invalidated = invalidated.iter().any(|value| {
                    matches!(value, Value::String(name) if TRACKED_PROPERTIES.contains(&name.as_str()))
                });

                if !has_tracked_prop && !has_tracked_invalidated {
                    continue;
                }

                let needs_position = player.update(props, self.artwork_filter);

                // Players need not signal Position when a different track starts.
                needs_position || has_tracked_invalidated || !player.ready
            } else {
                continue;
            };

            if refetch {
                refetches.push(Refetch {
                    name: player.name.clone(),
                    owner: player.owner.clone(),
                });
            }

            player.refresh.changed();
            changed = true;
        }

        (changed, refetches)
    }
}

const TRACKED_PROPERTIES: &[&str] = &[
    "Metadata",
    "PlaybackStatus",
    "Position",
    "Rate",
    "CanControl",
    "CanPlay",
    "CanPause",
    "CanGoNext",
    "CanGoPrevious",
    "CanSeek",
];

impl stilra_dbus::Service for Players {
    const BUS: stilra_dbus::ServiceBus = stilra_dbus::ServiceBus::Session;
    type Event = bool;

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
