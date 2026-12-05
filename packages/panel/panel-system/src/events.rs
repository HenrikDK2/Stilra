use crate::{
    BROKER, Change, Pending, SERVICES, Service, System, battery, network,
    objects::{MANAGER, PROPS, entries},
};

use std::io;
use stilra_dbus::{Kind, Message, Value};

const NAME_OWNER_CHANGED: &str = "NameOwnerChanged";
const INTERFACES_ADDED: &str = "InterfacesAdded";
const INTERFACES_REMOVED: &str = "InterfacesRemoved";
const PROPERTIES_CHANGED: &str = "PropertiesChanged";
const PROFILE_UPDATED: &str = "Updated";
const LOGIN1_PATH: &str = "/org/freedesktop/login1";
const LOGIN1_MANAGER: &str = "org.freedesktop.login1.Manager";
const NETWORK_OBJECTS_ROOT: &str = "/org/freedesktop";
const BLUETOOTH_OBJECTS_ROOT: &str = "/";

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
    fn owner_changed(&mut self, service: Change, owner: String) -> io::Result<()> {
        self.pending.retain(|_, (target, _)| *target != service);
        self.services[service as usize] = Service {
            owner,
            objects: Default::default(),
        };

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
            Change::Network | Change::Bluetooth => {
                let path = if service == Change::Network {
                    NETWORK_OBJECTS_ROOT
                } else {
                    BLUETOOTH_OBJECTS_ROOT
                };
                let message = Message::call(
                    self.owner(service)?,
                    path,
                    MANAGER,
                    "GetManagedObjects",
                    vec![],
                );
                self.send(service, message, Pending::Managed)
            }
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

    /// Record a new object, and fetch the settings of new network profiles.
    fn added(&mut self, service: Change, path: String, interfaces: Value) -> io::Result<()> {
        let objects = &mut self.services[service as usize].objects;

        if service == Change::Network {
            objects.added(path.clone(), interfaces);

            if objects.get(&path, network::PROFILE).is_some() {
                self.profile(path)?;
            }
        } else {
            objects.added(path, interfaces);
        }

        Ok(())
    }

    /// Apply one bus message and report which service snapshot changed.
    pub(super) fn event(&mut self, msg: Message) -> io::Result<Option<Change>> {
        match msg.kind {
            Kind::Return | Kind::Error => self.reply(msg),
            Kind::Signal => self.signal(msg),
            Kind::Call => self.agent_call(msg),
        }
    }

    /// Accept replies from the service owner, or from the broker for
    /// owner lookups and errors.
    fn reply_is_trusted(&self, msg: &Message, service: Change, pending: &Pending) -> bool {
        let sender = msg.sender.as_deref();
        let from_broker = sender == Some(BROKER);
        let broker_may_answer = matches!(pending, Pending::Owner) || msg.kind == Kind::Error;

        (from_broker && broker_may_answer) || sender == self.owner(service).ok()
    }

    fn reply(&mut self, mut msg: Message) -> io::Result<Option<Change>> {
        let Some(serial) = msg.reply_serial else {
            return Ok(None);
        };

        let Some((service, pending)) = self.pending.get(&serial) else {
            return Ok(None);
        };

        if !self.reply_is_trusted(&msg, *service, pending) {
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
            if !matches!(pending, Pending::Owner) {
                self.last_error = msg.error_name;
            }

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
            (Pending::Owner, Some(Value::String(owner))) => self.owner_changed(service, owner)?,
            (Pending::Managed, Some(value)) => {
                for (path, interfaces) in entries(value) {
                    self.added(service, path, interfaces)?;
                }
            }
            (Pending::Properties(path, interface), Some(value)) => {
                let objects = &mut self.services[service as usize].objects;

                if service == Change::Battery || objects.get(&path, &interface).is_some() {
                    let props = objects.props(path, interface);
                    *props = Default::default();
                    props.update(value);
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

    fn signal(&mut self, mut msg: Message) -> io::Result<Option<Change>> {
        let sender = msg.sender.as_deref().unwrap_or("");
        let interface = msg.interface.as_deref().unwrap_or("");
        let member = msg.member.as_deref().unwrap_or("");

        if sender == BROKER && interface == BROKER && member == NAME_OWNER_CHANGED {
            return self.name_owner_signal(&mut msg);
        }

        let Some(path) = msg.path else {
            return Ok(None);
        };

        let Some(service) = SERVICES
            .into_iter()
            .find(|&candidate| self.owner(candidate).ok() == Some(sender))
        else {
            return Ok(None);
        };

        let mut body = msg.body.into_iter();

        match (interface, member) {
            (MANAGER, INTERFACES_ADDED) => {
                if let (Some(Value::Path(path)), Some(interfaces)) = (body.next(), body.next()) {
                    self.added(service, path, interfaces)?;
                }
            }
            (MANAGER, INTERFACES_REMOVED) => {
                if let (Some(Value::Path(path)), Some(interfaces)) = (body.next(), body.next()) {
                    self.interfaces_removed(service, &path, interfaces);
                }
            }
            (PROPS, PROPERTIES_CHANGED) => {
                if !self.properties_changed(service, path, &mut body)? {
                    return Ok(None);
                }
            }
            (network::PROFILE, PROFILE_UPDATED) if service == Change::Network => {
                self.profile(path)?;
            }
            _ => return Ok(None),
        }

        if service == Change::Bluetooth {
            self.sync_discovery();
        }

        Ok(Some(service))
    }

    /// Handle `NameOwnerChanged` for the services this crate watches.
    fn name_owner_signal(&mut self, msg: &mut Message) -> io::Result<Option<Change>> {
        if let [Value::String(name), _, Value::String(_)] = msg.body.as_slice()
            && let Some(service) = SERVICES.into_iter().find(|s| s.name() == name)
            && let Some(Value::String(owner)) = msg.body.pop()
        {
            self.owner_changed(service, owner)?;
            return Ok(Some(service));
        }

        Ok(None)
    }

    fn interfaces_removed(&mut self, service: Change, path: &str, interfaces: Value) {
        self.services[service as usize]
            .objects
            .remove(path, interfaces);

        let profile_gone = self.objects(service).get(path, network::PROFILE).is_none();

        if service == Change::Network && profile_gone {
            self.profiles.forget(path);
        }
    }

    /// Merge changed properties. Returns false when the object is unknown.
    fn properties_changed(
        &mut self,
        service: Change,
        path: String,
        body: &mut impl Iterator<Item = Value>,
    ) -> io::Result<bool> {
        let (
            Some(Value::String(interface)),
            Some(changed_values),
            Some(Value::Array(_, invalidated)),
        ) = (body.next(), body.next(), body.next())
        else {
            return Ok(true);
        };

        let Some(props) = self.services[service as usize]
            .objects
            .existing(&path, &interface)
        else {
            return Ok(false);
        };

        props.update(changed_values);

        if !invalidated.is_empty() {
            self.properties(service, path, interface)?;
        }

        Ok(true)
    }
}
