use crate::{Playback, Player};
use shared_dbus::{Connection, Kind, Message, Value};
use std::collections::{BTreeMap, HashMap};
use std::io;

const PREFIX: &str = "org.mpris.MediaPlayer2.";
const PATH: &str = "/org/mpris/MediaPlayer2";
const INTERFACE: &str = "org.mpris.MediaPlayer2.Player";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const BUS: &str = "org.freedesktop.DBus";

/// Match rules that deliver player appearance, property and seek signals.
const MATCH_RULES: [&str; 3] = [
    concat!(
        "type='signal',",
        "sender='org.freedesktop.DBus',",
        "interface='org.freedesktop.DBus',",
        "member='NameOwnerChanged',",
        "arg0namespace='org.mpris.MediaPlayer2'",
    ),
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

/// A bus call whose reply is still awaited, keyed by serial in `Players::pending`.
enum Request {
    /// `ListNames` at startup.
    List,
    /// `GetNameOwner` for a well-known player name.
    Owner(String),
    /// `GetAll` on the owner of a player.
    Properties { name: String, owner: String },
}

impl Request {
    fn player_name(&self) -> Option<&str> {
        match self {
            Request::Owner(name) | Request::Properties { name, .. } => Some(name),
            Request::List => None,
        }
    }
}

/// A player whose properties must be fetched again.
struct Refetch {
    name: String,
    owner: String,
}

/// Players remain hidden until their first property snapshot arrives.
#[derive(Default)]
pub struct Players {
    players: BTreeMap<String, Player>,
    pending: HashMap<u32, Request>,
}

/// Playback control sent to the active player.
#[derive(Clone, Copy)]
pub enum Transport {
    PlayPause,
    Next,
    Previous,
}

impl Players {
    /// Players with a property snapshot, ordered by bus name.
    pub fn all(&self) -> impl Iterator<Item = &Player> {
        self.players.values().filter(|player| player.ready)
    }

    /// Prefers a playing player, then a paused one, then any.
    pub fn active(&self) -> Option<&Player> {
        self.all()
            .find(|player| player.playback == Playback::Playing)
            .or_else(|| {
                self.all()
                    .find(|player| player.playback == Playback::Paused)
            })
            .or_else(|| self.all().next())
    }

    pub(crate) fn command(&self, bus: &mut Connection, command: Transport) -> io::Result<()> {
        let player = self.active().ok_or(io::ErrorKind::NotConnected)?;

        let member = match command {
            Transport::PlayPause => "PlayPause",
            Transport::Next => "Next",
            Transport::Previous => "Previous",
        };

        let call = Message::call(&player.owner, PATH, INTERFACE, member, vec![]);
        bus.send(call)?;

        Ok(())
    }

    pub(crate) fn start(&mut self, bus: &mut Connection) -> io::Result<()> {
        for rule in MATCH_RULES {
            bus.add_match(rule)?;
        }

        let serial = bus.send(Message::bus("ListNames", vec![]))?;
        self.pending.insert(serial, Request::List);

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
        let request = Request::Properties {
            name: name.into(),
            owner: owner.into(),
        };

        self.pending.insert(serial, request);

        Ok(())
    }

    fn replace(&mut self, bus: &mut Connection, name: &str, owner: &str) -> io::Result<()> {
        self.pending
            .retain(|_, request| request.player_name() != Some(name));
        self.players.remove(name);

        // An empty owner means the player left the bus.
        if !owner.is_empty() {
            let player = Player::new(name.into(), owner.into());
            self.players.insert(name.into(), player);
            self.refresh(bus, name, owner)?;
        }

        Ok(())
    }

    /// Returns whether a visible player changed.
    pub(crate) fn handle(&mut self, bus: &mut Connection, msg: &Message) -> io::Result<bool> {
        if matches!(msg.kind, Kind::Return | Kind::Error)
            && let Some(request) = msg
                .reply_serial
                .and_then(|serial| self.pending.remove(&serial))
        {
            if msg.kind == Kind::Error {
                return Ok(false);
            }

            return self.handle_reply(bus, request, msg);
        }

        if msg.kind != Kind::Signal {
            return Ok(false);
        }

        if msg.sender.as_deref() == Some(BUS)
            && msg.interface.as_deref() == Some(BUS)
            && msg.member.as_deref() == Some("NameOwnerChanged")
            && let [Value::String(name), _, Value::String(owner)] = msg.body.as_slice()
            && name.starts_with(PREFIX)
        {
            self.replace(bus, name, owner)?;
            return Ok(true);
        }

        if msg.path.as_deref() != Some(PATH) {
            return Ok(false);
        }

        self.handle_player_signal(bus, msg)
    }

    fn handle_reply(
        &mut self,
        bus: &mut Connection,
        request: Request,
        msg: &Message,
    ) -> io::Result<bool> {
        let from_bus = msg.sender.as_deref() == Some(BUS);

        match (request, msg.body.as_slice()) {
            (Request::List, [Value::Array(_, names)]) if from_bus => {
                self.request_owners(bus, names)?;
            }
            (Request::Owner(name), [Value::String(owner)]) if from_bus => {
                self.replace(bus, &name, owner)?;
            }
            (Request::Properties { name, owner }, [props])
                if msg.sender.as_ref() == Some(&owner) =>
            {
                return Ok(self.apply_snapshot(name, owner, props));
            }

            _ => {}
        }

        Ok(false)
    }

    /// Asks for the owner of each unseen player name in a `ListNames` reply.
    fn request_owners(&mut self, bus: &mut Connection, names: &[Value]) -> io::Result<()> {
        for value in names {
            if let Value::String(name) = value
                && name.starts_with(PREFIX)
                && !self.players.contains_key(name)
            {
                let serial = bus.send(Message::bus("GetNameOwner", vec![value.clone()]))?;
                self.pending.insert(serial, Request::Owner(name.clone()));
            }
        }

        Ok(())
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
        player.update(props);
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
                    player.update(props);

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
