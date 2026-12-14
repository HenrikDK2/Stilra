use std::io;

use stilra_dbus::{Connection, Kind, Message, Value};
use stilra_sys::time::monotonic_ns;

use super::{BUS, DAEMON, Event, FUSE_NS, MountService, Phase, RETRY_NS, protocol};

impl MountService {
    pub(super) fn message(
        &mut self,
        bus: &mut Connection,
        message: &Message,
    ) -> io::Result<Option<Event>> {
        if let Some(event) = self.auth_message(bus, message)? {
            return Ok(Some(event));
        }
        let Some(active) = &mut self.active else {
            return Ok(None);
        };
        if message.sender.as_deref() == Some(BUS)
            && message.kind == Kind::Signal
            && message.interface.as_deref() == Some(BUS)
            && message.member.as_deref() == Some("NameOwnerChanged")
            && matches!(message.body.as_slice(), [Value::String(name), Value::String(old), _]
                if name == DAEMON && active.owner.as_ref() == Some(old))
        {
            return self.fail(bus, protocol::unavailable());
        }
        if !matches!(message.kind, Kind::Return | Kind::Error) {
            return Ok(None);
        }
        let (serial, sender) = match active.phase {
            Phase::FindOwner(serial) | Phase::Activate(serial) | Phase::Owner(serial) => {
                (serial, BUS)
            }
            Phase::Mount(serial) | Phase::Resolve(serial) => {
                (serial, active.owner.as_deref().unwrap_or(""))
            }
            Phase::Delay(_) => return Ok(None),
        };
        if message.reply_serial != Some(serial) || message.sender.as_deref() != Some(sender) {
            return Ok(None);
        }
        match active.phase {
            Phase::FindOwner(_) => self.find_owner(bus, message),
            Phase::Activate(_) => self.activated(bus),
            Phase::Owner(_) => self.owner(bus, message),
            Phase::Mount(_) => {
                if let Some(authentication) = active.authentication.take() {
                    super::auth::abort(bus, &authentication.call)?;
                }
                active.deadline = monotonic_ns().saturating_add(FUSE_NS);
                active.phase = Phase::Delay(monotonic_ns().saturating_add(RETRY_NS));
                Ok(None)
            }
            Phase::Resolve(_) => self.resolved(bus, message),
            Phase::Delay(_) => Ok(None),
        }
    }

    fn find_owner(&mut self, bus: &mut Connection, message: &Message) -> io::Result<Option<Event>> {
        if message.kind == Kind::Error
            && message.error_name.as_deref() == Some("org.freedesktop.DBus.Error.NameHasNoOwner")
        {
            let serial = bus.send(Message::bus(
                "StartServiceByName",
                vec![Value::String(DAEMON.into()), Value::U32(0)],
            ))?;
            self.active.as_mut().unwrap().phase = Phase::Activate(serial);
            return Ok(None);
        }
        self.owner(bus, message)
    }

    fn activated(&mut self, bus: &mut Connection) -> io::Result<Option<Event>> {
        // Activation metadata can be absent while the daemon already owns its
        // name. Resolve once after either activation result; never retry activation.
        let serial = bus.send(Message::bus(
            "GetNameOwner",
            vec![Value::String(DAEMON.into())],
        ))?;
        self.active.as_mut().unwrap().phase = Phase::Owner(serial);
        Ok(None)
    }

    fn owner(&mut self, bus: &mut Connection, message: &Message) -> io::Result<Option<Event>> {
        let [Value::String(owner)] = message.body.as_slice() else {
            return self.fail(bus, protocol::unavailable());
        };
        let Some(own_name) = message
            .destination
            .as_deref()
            .filter(|name| name.starts_with(':'))
        else {
            return self.fail(bus, protocol::unavailable());
        };
        if message.kind != Kind::Return || !owner.starts_with(':') {
            return self.fail(bus, protocol::unavailable());
        }
        let active = self.active.as_mut().unwrap();
        let serial = bus.send(protocol::tracker(
            owner,
            "MountLocation",
            vec![
                protocol::spec(&active.location),
                Value::Struct(vec![
                    Value::String(own_name.into()),
                    Value::Path(active.callback.clone()),
                ]),
            ],
        ))?;
        active.owner = Some(owner.clone());
        active.phase = Phase::Mount(serial);
        Ok(None)
    }

    fn resolved(&mut self, bus: &mut Connection, message: &Message) -> io::Result<Option<Event>> {
        let active = self.active.as_mut().unwrap();
        let result = if message.kind == Kind::Return {
            protocol::mounted(&message.body, &active.location)
        } else {
            Err(io::Error::other(
                "Could not connect to this network location",
            ))
        };
        match result {
            Ok(path) => {
                let active = self.active.take().unwrap();
                Ok(Some(Event::Ready {
                    request: active.request,
                    location: active.location,
                    path,
                }))
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                active.phase = Phase::Delay(monotonic_ns().saturating_add(RETRY_NS));
                Ok(None)
            }
            Err(error) => self.fail(bus, error),
        }
    }
}
