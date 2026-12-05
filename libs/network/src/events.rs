use super::{Network, PROFILE, Pending};
use std::io;
use stilra_dbus::{
    Connection, Kind, Message, Value,
    object_manager::{ObjectChange, Objects, PROPS},
};

const BROKER: &str = "org.freedesktop.DBus";

impl Network {
    /// Apply a bus message and report whether observers should refresh.
    pub fn dispatch(&mut self, bus: &mut Connection, msg: &mut Message) -> io::Result<bool> {
        let generation = self.mirror.generation();
        let profiles = &mut self.profiles;
        let mut followups = Vec::new();
        let handled = self
            .mirror
            .dispatch(bus, msg, |change, objects| match change {
                ObjectChange::Added(path) if objects.get(path, PROFILE).is_some() => {
                    followups.push(Pending::Profile(path.into()));
                }
                ObjectChange::Removed(path) if objects.get(path, PROFILE).is_none() => {
                    profiles.forget(path);
                }
                ObjectChange::Properties {
                    path,
                    interface,
                    invalidated: true,
                } => {
                    followups.push(Pending::Properties(path.into(), interface.into()));
                }
                _ => {}
            })?;

        if self.mirror.generation() != generation {
            self.profiles = Objects::default();
            self.pending.clear();
            return Ok(true);
        }

        if handled {
            for followup in followups {
                self.request(bus, followup)?;
            }

            if msg.kind == Kind::Error {
                self.last_error = msg.error_name.take();
            }

            return Ok(true);
        }

        match msg.kind {
            Kind::Return | Kind::Error => Ok(self.reply(msg)),
            Kind::Signal
                if self.is_owner_message(msg)
                    && msg.interface.as_deref() == Some(PROFILE)
                    && msg.member.as_deref() == Some("Updated")
                    && let Some(path) = msg.path.take() =>
            {
                self.request(bus, Pending::Profile(path))?;
                Ok(true)
            }

            _ => Ok(false),
        }
    }

    fn request(&mut self, bus: &mut Connection, pending: Pending) -> io::Result<()> {
        let owner = self.owner()?;

        let msg = match &pending {
            Pending::Profile(path) => Message::call(owner, path, PROFILE, "GetSettings", vec![]),
            Pending::Properties(path, interface) => Message::call(
                owner,
                path,
                PROPS,
                "GetAll",
                vec![Value::String(interface.clone())],
            ),
            Pending::Command => unreachable!("command already carries its message"),
        };

        self.send(bus, msg, pending)
    }

    fn is_owner_message(&self, msg: &Message) -> bool {
        self.mirror
            .owner()
            .is_some_and(|owner| msg.sender.as_deref() == Some(owner))
    }

    fn reply(&mut self, msg: &mut Message) -> bool {
        let Some(serial) = msg.reply_serial else {
            return false;
        };

        if !self.pending.contains_key(&serial)
            || !(self.is_owner_message(msg)
                || msg.kind == Kind::Error && msg.sender.as_deref() == Some(BROKER))
        {
            return false;
        }

        let pending = self.pending.remove(&serial).unwrap();

        if msg.kind == Kind::Error {
            self.last_error = msg.error_name.take();
            return true;
        }

        match (pending, msg.body.pop()) {
            (Pending::Properties(path, interface), Some(value)) => {
                self.mirror.replace_properties(path, interface, value);
            }
            (Pending::Profile(path), Some(value))
                if self.mirror.properties(&path, PROFILE).is_some() =>
            {
                self.profiles.forget(&path);
                self.profiles.added(path, value);
            }

            (Pending::Command, _) => return false,
            _ => {}
        }

        true
    }
}
