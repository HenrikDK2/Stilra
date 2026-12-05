//! MPRIS discovery, snapshots and playback commands on an application-owned session bus.
#![forbid(unsafe_code)]

mod player;

pub use player::{Playback, Player};
use std::collections::{BTreeMap, HashMap};
use std::io;
use stilra_dbus::{Connection, Kind, Message, NameWatch, OwnerChange, Value};

const NAMESPACE: &str = "org.mpris.MediaPlayer2";
const PATH: &str = "/org/mpris/MediaPlayer2";
const INTERFACE: &str = "org.mpris.MediaPlayer2.Player";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";

/// Match rules that deliver player property and seek signals.
const MATCH_RULES: [&str; 2] = [
    concat!(
        "type='signal',",
        "path='/org/mpris/MediaPlayer2',",
        "interface='org.freedesktop.DBus.Properties',",
        "member='PropertiesChanged',",
        "arg0='org.mpris.MediaPlayer2.Player'",
    ),
    concat!(
        "type='signal',",
        "path='/org/mpris/MediaPlayer2',",
        "interface='org.mpris.MediaPlayer2.Player',",
        "member='Seeked'",
    ),
];

/// A `GetAll` call on the owner of a player whose reply is still awaited, keyed by serial in
/// `Players::pending`.
struct Request {
    name: String,
    owner: String,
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
    pending: HashMap<u32, Request>,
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
        for rule in MATCH_RULES {
            bus.add_match(rule)?;
        }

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

        let member = match command {
            Transport::PlayPause => "PlayPause",
            Transport::Next => "Next",
            Transport::Previous => "Previous",
        };

        let call = Message::call(&player.owner, PATH, INTERFACE, member, vec![]);
        bus.send(call)?;

        Ok(())
    }

    fn refresh(&mut self, bus: &mut Connection, name: &str, owner: &str) -> io::Result<()> {
        let serial = bus.send(Message::call(
            owner,
            PATH,
            PROPERTIES,
            "GetAll",
            vec![Value::String(INTERFACE.into())],
        ))?;
        let request = Request {
            name: name.into(),
            owner: owner.into(),
        };

        self.pending.insert(serial, request);

        Ok(())
    }

    fn replace(&mut self, bus: &mut Connection, change: OwnerChange) -> io::Result<()> {
        let name = change.name;

        self.pending.retain(|_, request| request.name != name);
        self.players.remove(&name);

        // No owner means the player left the bus.
        if let Some(owner) = change.owner {
            let player = Player::new(name.clone(), owner.clone());
            self.players.insert(name.clone(), player);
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

        if matches!(msg.kind, Kind::Return | Kind::Error)
            && let Some(request) = msg
                .reply_serial
                .and_then(|serial| self.pending.remove(&serial))
        {
            if msg.kind == Kind::Error {
                return Ok(false);
            }

            return Ok(self.handle_snapshot(request, msg));
        }

        if msg.kind != Kind::Signal {
            return Ok(false);
        }

        if msg.path.as_deref() != Some(PATH) {
            return Ok(false);
        }

        self.handle_player_signal(bus, msg)
    }

    /// A `GetAll` reply; ignored when it does not come from the owner we asked.
    fn handle_snapshot(&mut self, request: Request, msg: &Message) -> bool {
        match msg.body.as_slice() {
            [props] if msg.sender.as_ref() == Some(&request.owner) => {
                self.apply_snapshot(request.name, request.owner, props)
            }
            _ => false,
        }
    }

    /// Replaces the player with a fresh one built from a full property snapshot.
    /// Ignores snapshots from a previous owner.
    fn apply_snapshot(&mut self, name: String, owner: String, props: &Value) -> bool {
        let Some(player) = self.players.get_mut(&name) else {
            return false;
        };

        if player.owner != owner {
            return false;
        }

        *player = Player::new(name, owner);
        player.update(props, self.artwork_filter);
        player.ready = true;

        true
    }

    /// Applies `Seeked` and `PropertiesChanged` from the sender to its players.
    fn handle_player_signal(&mut self, bus: &mut Connection, msg: &Message) -> io::Result<bool> {
        let mut refetches = vec![];
        let mut changed = false;

        for player in self
            .players
            .values_mut()
            .filter(|player| Some(&player.owner) == msg.sender.as_ref())
        {
            match (
                msg.interface.as_deref(),
                msg.member.as_deref(),
                msg.body.as_slice(),
            ) {
                (Some(INTERFACE), Some("Seeked"), [Value::I64(position_us)]) => {
                    player.seek(*position_us);
                }
                (
                    Some(PROPERTIES),
                    Some("PropertiesChanged"),
                    [
                        Value::String(interface),
                        props,
                        Value::Array(_, invalidated),
                    ],
                ) if interface == INTERFACE => {
                    player.update(props, self.artwork_filter);

                    // Invalidated properties carry no value; fetch them all again.
                    if !invalidated.is_empty() {
                        refetches.push(Refetch {
                            name: player.name.clone(),
                            owner: player.owner.clone(),
                        });
                    }
                }
                _ => continue,
            }

            changed = true;
        }

        for refetch in refetches {
            self.refresh(bus, &refetch.name, &refetch.owner)?;
        }

        Ok(changed)
    }
}
