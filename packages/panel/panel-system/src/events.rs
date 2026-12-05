use crate::{BROKER, Change, Pending, SERVICES, System, battery, network, objects::PROPS};

use std::io;
use stilra_dbus::{Kind, Message, Value, object_manager::ObjectChange};

const PROFILE_UPDATED: &str = "Updated";
const LOGIN1_PATH: &str = "/org/freedesktop/login1";
const LOGIN1_MANAGER: &str = "org.freedesktop.login1.Manager";

enum FollowUp {
    Profile(String),
    Properties(String, String),
}

impl System {
    /// Request every property of one interface on one object.
    fn properties(&mut self, service: Change, path: String, interface: String) -> io::Result<()> {
        let msg = Message::call(
            self.owner(service)?,
            &path,
            PROPS,
            "GetAll",
            vec![Value::String(interface.clone())],
        );
        self.send(service, msg, Pending::Properties(path, interface))
    }

    /// Reset a service snapshot for a new owner and start its initial queries.
    fn owner_changed(&mut self, service: Change) -> io::Result<()> {
        self.pending.retain(|_, (target, _)| *target != service);

        if service == Change::Network {
            self.profiles = Default::default();
        }

        if service == Change::Bluetooth {
            self.bluetooth_agent = Default::default();
        }

        if service == Change::Brightness {
            self.session_path = None;
        }

        if self.owner(service).is_err() {
            return Ok(());
        }

        match service {
            Change::Network | Change::Bluetooth => Ok(()),
            Change::Battery => {
                self.properties(service, battery::DISPLAY.into(), battery::DEVICE.into())
            }
            Change::Brightness => {
                let message = Message::call(
                    self.owner(service)?,
                    LOGIN1_PATH,
                    LOGIN1_MANAGER,
                    "GetSessionByPID",
                    vec![Value::U32(std::process::id())],
                );
                self.send(service, message, Pending::Session)
            }
        }
    }

    fn profile(&mut self, path: String) -> io::Result<()> {
        let msg = Message::call(
            self.owner(Change::Network)?,
            &path,
            network::PROFILE,
            "GetSettings",
            vec![],
        );
        self.send(Change::Network, msg, Pending::Profile(path))
    }

    fn mirror_event(&mut self, service: Change, msg: &mut Message) -> io::Result<bool> {
        let (Some(mirror), Some(bus)) = (&mut self.services[service as usize], &mut self.bus)
        else {
            return Ok(false);
        };
        let generation = mirror.generation();
        let mut followups = Vec::new();
        let profiles = &mut self.profiles;
        let handled = mirror.dispatch(bus, msg, |change, objects| match change {
            ObjectChange::Added(path)
                if service == Change::Network && objects.get(path, network::PROFILE).is_some() =>
            {
                followups.push(FollowUp::Profile(path.into()));
            }

            ObjectChange::Removed(path)
                if service == Change::Network && objects.get(path, network::PROFILE).is_none() =>
            {
                profiles.forget(path);
            }

            ObjectChange::Properties {
                path,
                interface,
                invalidated: true,
            } => {
                followups.push(FollowUp::Properties(path.into(), interface.into()));
            }
            _ => {}
        })?;

        if mirror.generation() != generation {
            self.owner_changed(service)?;
        } else if handled {
            for followup in followups {
                match followup {
                    FollowUp::Profile(path) => self.profile(path)?,
                    FollowUp::Properties(path, interface) => {
                        self.properties(service, path, interface)?
                    }
                }
            }

            if msg.kind == Kind::Error {
                self.last_error = msg.error_name.take();
            }

            if service == Change::Bluetooth {
                self.sync_discovery();
            }
        }

        Ok(handled)
    }

    /// Apply one bus message and report which service snapshot changed.
    pub(super) fn event(&mut self, mut msg: Message) -> io::Result<Option<Change>> {
        for service in SERVICES {
            if self.mirror_event(service, &mut msg)? {
                return Ok(Some(service));
            }
        }

        match msg.kind {
            Kind::Return | Kind::Error => self.reply(msg),
            Kind::Signal => self.signal(msg),
            Kind::Call => self.agent_call(msg),
        }
    }

    /// Accept replies from the service owner, or from the broker for errors.
    fn reply_is_trusted(&self, msg: &Message, service: Change) -> bool {
        let sender = msg.sender.as_deref();

        (sender == Some(BROKER) && msg.kind == Kind::Error)
            || self.owner(service).is_ok_and(|owner| sender == Some(owner))
    }

    fn reply(&mut self, mut msg: Message) -> io::Result<Option<Change>> {
        let Some(serial) = msg.reply_serial else {
            return Ok(None);
        };

        let Some((service, _)) = self.pending.get(&serial) else {
            return Ok(None);
        };

        if !self.reply_is_trusted(&msg, *service) {
            return Ok(None);
        }

        let (service, pending) = self.pending.remove(&serial).unwrap();

        if matches!(
            pending,
            Pending::RegisterAgent | Pending::Pair | Pending::Discovery(..)
        ) {
            let success = msg.kind == Kind::Return;

            if !success {
                self.last_error = msg.error_name;
            }

            self.bluetooth_reply(pending, success)?;
            return Ok(Some(service));
        }

        if msg.kind == Kind::Error {
            self.last_error = msg.error_name;

            return Ok(Some(service));
        }

        let value = msg.body.pop();

        if matches!(pending, Pending::Command) {
            return Ok(None);
        }

        self.apply_reply(service, pending, value)?;

        Ok(Some(service))
    }

    /// Store the payload of a successful reply in the matching snapshot.
    fn apply_reply(
        &mut self,
        service: Change,
        pending: Pending,
        value: Option<Value>,
    ) -> io::Result<()> {
        match (pending, value) {
            (Pending::Properties(path, interface), Some(value)) => {
                if let Some(mirror) = &mut self.services[service as usize] {
                    mirror.replace_properties(path, interface, value);
                }
            }
            (Pending::Profile(path), Some(value)) => {
                if self.objects(service).get(&path, network::PROFILE).is_some() {
                    self.profiles.forget(&path);
                    self.profiles.added(path, value);
                }
            }
            (Pending::Session, Some(Value::Path(path))) => {
                self.session_path = Some(path);
                self.backlight = crate::Backlight::read(&self.backlights);
            }
            (Pending::SetBrightness, _) => {
                if let Err(error) = self.refresh_brightness() {
                    self.backlight = None;
                    self.last_error = Some(error.to_string());
                }
            }
            _ => {}
        }

        Ok(())
    }

    fn signal(&mut self, msg: Message) -> io::Result<Option<Change>> {
        if self
            .owner(Change::Network)
            .ok()
            .is_some_and(|owner| msg.sender.as_deref() == Some(owner))
            && msg.interface.as_deref() == Some(network::PROFILE)
            && msg.member.as_deref() == Some(PROFILE_UPDATED)
            && let Some(path) = msg.path
        {
            self.profile(path)?;
            return Ok(Some(Change::Network));
        }

        Ok(None)
    }
}
