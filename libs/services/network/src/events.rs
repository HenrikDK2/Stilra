use super::{LinkEvent, Network, PROFILE, Pending, active, links};
use std::io;
use stilra_dbus::{
    Connection, Kind, Message, Proxy,
    object_manager::{ObjectChange, Objects},
};

impl Network {
    /// Apply a bus message and report whether observers should refresh.
    pub fn dispatch(&mut self, bus: &mut Connection, msg: &mut Message) -> io::Result<bool> {
        self.links.clear();
        self.identity_changed = false;
        let changed = self.apply(bus, msg)?;

        if changed {
            self.reconcile(bus)?;
        }

        Ok(changed)
    }

    fn apply(&mut self, bus: &mut Connection, msg: &mut Message) -> io::Result<bool> {
        let generation = self.mirror.generation();
        let profiles = &mut self.profiles;
        let links = &mut self.links;
        let identity = &mut self.identity_changed;
        let mut followups = Vec::new();
        let handled = self.mirror.dispatch(bus, msg, |change, objects| {
            if let Some(event) = links::observation(&change, objects, profiles) {
                links.push(event);
            }
            *identity |= active::identity_change(&change);
            match change {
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
            }
        })?;

        if self.mirror.generation() != generation {
            links.push(LinkEvent::Reset);
            self.identity_changed = true;
            self.profiles = Objects::default();
            self.pending.clear();
            return Ok(true);
        }

        if handled {
            if msg.kind == Kind::Return {
                links.push(LinkEvent::Ready);
                self.identity_changed = true;
            }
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
                    && let Some(event) = self.link_signal(msg) =>
            {
                self.links.push(event);
                Ok(true)
            }
            Kind::Signal
                if self.is_owner_message(msg)
                    && Proxy::new("", PROFILE).signal(msg, "Updated").is_some()
                    && let Some(path) = msg.path.take() =>
            {
                self.request(bus, Pending::Profile(path))?;
                Ok(true)
            }

            _ => Ok(false),
        }
    }

    pub(super) fn request(&mut self, bus: &mut Connection, pending: Pending) -> io::Result<()> {
        let owner = self.owner()?;

        let msg = match &pending {
            Pending::Profile(path) => {
                stilra_dbus::Proxy::new(path, PROFILE).call(owner, "GetSettings", vec![])
            }
            Pending::Properties(path, interface) => {
                stilra_dbus::Proxy::new(path, interface).get_all(owner)
            }
            Pending::Command | Pending::Activate(_) | Pending::Disconnect(..) => {
                unreachable!("command already carries its message")
            }
        };

        self.pending.call(bus, msg, pending)
    }

    fn is_owner_message(&self, msg: &Message) -> bool {
        self.mirror
            .owner()
            .is_some_and(|owner| msg.sender.as_deref() == Some(owner))
    }

    fn reply(&mut self, msg: &mut Message) -> bool {
        let Some(pending) = self.pending.take_from(msg, self.mirror.owner()) else {
            return false;
        };

        if msg.kind == Kind::Error {
            if let Pending::Activate(link) = pending {
                let event = match msg.error_name.as_deref() {
                    Some("org.freedesktop.NetworkManager.SecretAgent.UserCanceled") => {
                        LinkEvent::Manual(link, None)
                    }
                    _ => LinkEvent::Failed(link),
                };
                self.links.push(event);
            }
            self.last_error = msg.error_name.take();
            return true;
        }

        match (pending, msg.body.pop()) {
            (Pending::Properties(path, interface), Some(value)) => {
                self.identity_changed |= active::identity_interface(&interface);
                self.mirror.replace_properties(path, interface, value);
            }
            (Pending::Profile(path), Some(value))
                if self.mirror.properties(&path, PROFILE).is_some() =>
            {
                self.profiles.forget(&path);
                self.profiles.added(path, value);
            }

            (Pending::Disconnect(link, path), _) => {
                self.links.push(LinkEvent::Manual(link, Some(path)))
            }
            (Pending::Command | Pending::Activate(_), _) => return false,
            _ => {}
        }

        true
    }
}
