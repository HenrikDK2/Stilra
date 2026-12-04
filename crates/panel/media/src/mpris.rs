use crate::{Playback, Player};
use shared_dbus::{Connection, Kind, Message, Value};
use std::collections::{BTreeMap, HashMap};
use std::io;

const PREFIX: &str = "org.mpris.MediaPlayer2.";
const PATH: &str = "/org/mpris/MediaPlayer2";
const INTERFACE: &str = "org.mpris.MediaPlayer2.Player";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const BUS: &str = "org.freedesktop.DBus";

enum Request {
    List,
    Owner(String),
    Properties(String, String),
}

/// Players remain hidden until their first property snapshot arrives.
#[derive(Default)]
pub struct Players {
    players: BTreeMap<String, Player>,
    pending: HashMap<u32, Request>,
}

#[derive(Clone, Copy)]
pub enum Transport {
    PlayPause,
    Next,
    Previous,
}

impl Players {
    pub fn all(&self) -> impl Iterator<Item = &Player> {
        self.players.values().filter(|p| p.ready)
    }

    pub fn active(&self) -> Option<&Player> {
        self.all()
            .find(|p| p.playback == Playback::Playing)
            .or_else(|| self.all().find(|p| p.playback == Playback::Paused))
            .or_else(|| self.all().next())
    }

    pub(crate) fn command(&self, bus: &mut Connection, cmd: Transport) -> io::Result<()> {
        let player = self.active().ok_or(io::ErrorKind::NotConnected)?;
        let member = match cmd {
            Transport::PlayPause => "PlayPause",
            Transport::Next => "Next",
            Transport::Previous => "Previous",
        };
        bus.send(Message::call(
            &player.owner,
            PATH,
            INTERFACE,
            member,
            vec![],
        ))?;
        Ok(())
    }

    pub(crate) fn start(&mut self, bus: &mut Connection) -> io::Result<()> {
        for rule in [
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
        ] {
            bus.add_match(rule)?;
        }
        self.pending
            .insert(bus.send(Message::bus("ListNames", vec![]))?, Request::List);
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
        self.pending
            .insert(serial, Request::Properties(name.into(), owner.into()));
        Ok(())
    }

    fn replace(&mut self, bus: &mut Connection, name: &str, owner: &str) -> io::Result<()> {
        self.pending.retain(|_, r| match r {
            Request::Owner(n) | Request::Properties(n, _) => n != name,
            Request::List => true,
        });
        self.players.remove(name);
        if !owner.is_empty() {
            self.players
                .insert(name.into(), Player::new(name.into(), owner.into()));
            self.refresh(bus, name, owner)?;
        }
        Ok(())
    }

    pub(crate) fn handle(&mut self, bus: &mut Connection, msg: &Message) -> io::Result<bool> {
        if matches!(msg.kind, Kind::Return | Kind::Error)
            && let Some(req) = msg.reply_serial.and_then(|s| self.pending.remove(&s))
        {
            if msg.kind == Kind::Error {
                return Ok(false);
            }
            match (req, msg.body.as_slice()) {
                (Request::List, [Value::Array(_, names)]) if msg.sender.as_deref() == Some(BUS) => {
                    for value in names {
                        if let Value::String(n) = value
                            && n.starts_with(PREFIX)
                            && !self.players.contains_key(n)
                        {
                            let serial =
                                bus.send(Message::bus("GetNameOwner", vec![value.clone()]))?;
                            self.pending.insert(serial, Request::Owner(n.clone()));
                        }
                    }
                }
                (Request::Owner(n), [Value::String(owner)])
                    if msg.sender.as_deref() == Some(BUS) =>
                {
                    self.replace(bus, &n, owner)?
                }
                (Request::Properties(n, owner), [props]) if msg.sender.as_ref() == Some(&owner) => {
                    if let Some(p) = self.players.get_mut(&n)
                        && p.owner == owner
                    {
                        *p = Player::new(n, owner);
                        p.update(props);
                        p.ready = true;
                        return Ok(true);
                    }
                }
                _ => {}
            }
            return Ok(false);
        }
        if msg.kind != Kind::Signal {
            return Ok(false);
        }
        if msg.sender.as_deref() == Some(BUS)
            && msg.interface.as_deref() == Some(BUS)
            && msg.member.as_deref() == Some("NameOwnerChanged")
            && let [Value::String(n), _, Value::String(owner)] = msg.body.as_slice()
            && n.starts_with(PREFIX)
        {
            self.replace(bus, n, owner)?;
            return Ok(true);
        }
        if msg.path.as_deref() != Some(PATH) {
            return Ok(false);
        }
        let mut refresh = vec![];
        let mut changed = false;
        for player in self
            .players
            .values_mut()
            .filter(|p| Some(&p.owner) == msg.sender.as_ref())
        {
            match (
                msg.interface.as_deref(),
                msg.member.as_deref(),
                msg.body.as_slice(),
            ) {
                (Some(INTERFACE), Some("Seeked"), [Value::I64(pos)]) => player.seek(*pos),
                (
                    Some(PROPERTIES),
                    Some("PropertiesChanged"),
                    [Value::String(iface), props, Value::Array(_, invalid)],
                ) if iface == INTERFACE => {
                    player.update(props);
                    if !invalid.is_empty() {
                        refresh.push((player.name.clone(), player.owner.clone()))
                    }
                }
                _ => continue,
            }
            changed = true;
        }
        for (name, owner) in refresh {
            self.refresh(bus, &name, &owner)?
        }
        Ok(changed)
    }
}
