use crate::{
    Change, Pending, SERVICES, Service, System, battery, network,
    objects::{MANAGER, PROPS, entries},
};

use shared_dbus::{Kind, Message, Value};
use std::io;

impl System {
    fn query(
        &mut self,
        service: Change,
        path: &str,
        interface: &str,
        member: &str,
        body: Vec<Value>,
        pending: Pending,
    ) -> io::Result<()> {
        let msg = Message::call(self.owner(service)?, path, interface, member, body);
        self.send(service, msg, pending)
    }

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

    fn owner_changed(&mut self, service: Change, owner: String) -> io::Result<()> {
        self.pending.retain(|_, (target, _)| *target != service);
        self.services[service as usize] = Service {
            owner,
            objects: Default::default(),
        };
        if service == Change::Network {
            self.profiles = Default::default();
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
                    "/org/freedesktop"
                } else {
                    "/"
                };
                self.query(
                    service,
                    path,
                    MANAGER,
                    "GetManagedObjects",
                    vec![],
                    Pending::Managed,
                )
            }
            Change::Battery => {
                self.properties(service, battery::DISPLAY.into(), battery::DEVICE.into())
            }
            Change::Brightness => self.query(
                service,
                "/org/freedesktop/login1",
                "org.freedesktop.login1.Manager",
                "GetSessionByPID",
                vec![Value::U32(std::process::id())],
                Pending::Session,
            ),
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

    pub(super) fn event(&mut self, msg: Message) -> io::Result<Option<Change>> {
        match msg.kind {
            Kind::Return | Kind::Error => self.reply(msg),
            Kind::Signal => self.signal(msg),
            Kind::Call => Ok(None),
        }
    }

    fn reply(&mut self, mut msg: Message) -> io::Result<Option<Change>> {
        let Some(serial) = msg.reply_serial else {
            return Ok(None);
        };
        let Some((service, pending)) = self.pending.get(&serial) else {
            return Ok(None);
        };
        let sender = msg.sender.as_deref();
        let broker = sender == Some("org.freedesktop.DBus");
        if !(broker && (matches!(pending, Pending::Owner) || msg.kind == Kind::Error))
            && sender != self.owner(*service).ok()
        {
            return Ok(None);
        }
        let (service, pending) = self.pending.remove(&serial).unwrap();
        if msg.kind == Kind::Error {
            if !matches!(pending, Pending::Owner) {
                self.last_error = msg.error_name;
            }
            return Ok(Some(service));
        }
        let value = msg.body.pop();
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
            (Pending::Command, _) => return Ok(None),
            (Pending::Session, Some(Value::Path(path))) => {
                self.session_path = Some(path);
                if self.backlight.is_some() && self.refresh_brightness().is_err() {
                    self.backlight = None;
                }
            }
            (Pending::SetBrightness, _) => {
                if let Err(error) = self.refresh_brightness() {
                    self.backlight = None;
                    self.last_error = Some(error.to_string());
                }
            }
            _ => {}
        }
        Ok(Some(service))
    }

    fn signal(&mut self, mut msg: Message) -> io::Result<Option<Change>> {
        let sender = msg.sender.as_deref().unwrap_or("");
        let interface = msg.interface.as_deref().unwrap_or("");
        let member = msg.member.as_deref().unwrap_or("");
        if sender == "org.freedesktop.DBus" && interface == sender && member == "NameOwnerChanged" {
            if let [Value::String(name), _, Value::String(_)] = msg.body.as_slice()
                && let Some(service) = SERVICES.into_iter().find(|s| s.name() == name)
                && let Some(Value::String(owner)) = msg.body.pop()
            {
                self.owner_changed(service, owner)?;
                return Ok(Some(service));
            }
            return Ok(None);
        }
        let Some(path) = msg.path else {
            return Ok(None);
        };
        let Some(service) = SERVICES
            .into_iter()
            .find(|&s| self.owner(s).ok() == Some(sender))
        else {
            return Ok(None);
        };
        let mut body = msg.body.into_iter();
        match (interface, member) {
            (MANAGER, "InterfacesAdded") => {
                if let (Some(Value::Path(path)), Some(interfaces)) = (body.next(), body.next()) {
                    self.added(service, path, interfaces)?;
                }
            }
            (MANAGER, "InterfacesRemoved") => {
                if let (Some(Value::Path(path)), Some(interfaces)) = (body.next(), body.next()) {
                    self.services[service as usize]
                        .objects
                        .remove(&path, interfaces);
                    if service == Change::Network
                        && self.objects(service).get(&path, network::PROFILE).is_none()
                    {
                        self.profiles.forget(&path);
                    }
                }
            }
            (PROPS, "PropertiesChanged") => {
                if let (
                    Some(Value::String(interface)),
                    Some(values),
                    Some(Value::Array(_, invalid)),
                ) = (body.next(), body.next(), body.next())
                {
                    let Some(props) = self.services[service as usize]
                        .objects
                        .existing(&path, &interface)
                    else {
                        return Ok(None);
                    };
                    props.update(values);
                    if !invalid.is_empty() {
                        self.properties(service, path, interface)?;
                    }
                }
            }
            (network::PROFILE, "Updated") if service == Change::Network => self.profile(path)?,
            _ => return Ok(None),
        }
        Ok(Some(service))
    }
}
