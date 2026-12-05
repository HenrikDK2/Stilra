use crate::{BROKER, Change, Pending, System, objects::PROPS};

use std::io;
use stilra_dbus::{Kind, Message, Value, object_manager::ObjectChange};

const LOGIN1_PATH: &str = "/org/freedesktop/login1";
const LOGIN1_MANAGER: &str = "org.freedesktop.login1.Manager";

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

        if service == Change::Brightness {
            self.session_path = None;
        }

        if self.owner(service).is_err() {
            return Ok(());
        }

        match service {
            Change::Network | Change::Bluetooth | Change::Battery => Ok(()),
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

    fn mirror_event(&mut self, service: Change, msg: &mut Message) -> io::Result<bool> {
        let (Some(mirror), Some(bus)) = (&mut self.services[service as usize], &mut self.bus)
        else {
            return Ok(false);
        };
        let generation = mirror.generation();
        let mut followups = Vec::new();
        let handled = mirror.dispatch(bus, msg, |change, _| {
            if let ObjectChange::Properties {
                path,
                interface,
                invalidated: true,
            } = change
            {
                followups.push((path.to_owned(), interface.to_owned()));
            }
        })?;

        if mirror.generation() != generation {
            self.owner_changed(service)?;
        } else if handled {
            for (path, interface) in followups {
                self.properties(service, path, interface)?;
            }

            if msg.kind == Kind::Error {
                self.last_error = msg.error_name.take();
            }
        }

        Ok(handled)
    }

    /// Apply one bus message and report which service snapshot changed.
    pub(super) fn event(&mut self, mut msg: Message) -> io::Result<Option<Change>> {
        if let (Some(network), Some(bus)) = (&mut self.network, &mut self.bus)
            && network.dispatch(bus, &mut msg)?
        {
            if msg.kind == Kind::Error {
                self.last_error = network.take_error();
            }

            return Ok(Some(Change::Network));
        }

        if let (Some(bluetooth), Some(bus)) = (&mut self.bluetooth, &mut self.bus)
            && bluetooth.dispatch(bus, &mut msg)?
        {
            if msg.kind == Kind::Error {
                self.last_error = bluetooth.take_error();
            }

            return Ok(Some(Change::Bluetooth));
        }

        if let (Some(battery), Some(bus)) = (&mut self.battery, &mut self.bus)
            && battery.dispatch(bus, &mut msg)?
        {
            if msg.kind == Kind::Error {
                self.last_error = battery.take_error();
            }

            return Ok(Some(Change::Battery));
        }

        if self.mirror_event(Change::Brightness, &mut msg)? {
            return Ok(Some(Change::Brightness));
        }

        match msg.kind {
            Kind::Return | Kind::Error => self.reply(msg),
            Kind::Signal => Ok(None),
            Kind::Call => {
                let (Some(bluetooth), Some(bus)) = (&mut self.bluetooth, &mut self.bus) else {
                    return Ok(None);
                };
                Ok(bluetooth
                    .dispatch_agent_call(bus, msg)?
                    .then_some(Change::Bluetooth))
            }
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

        if msg.kind == Kind::Error {
            self.last_error = msg.error_name;

            return Ok(Some(service));
        }

        let value = msg.body.pop();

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
}
