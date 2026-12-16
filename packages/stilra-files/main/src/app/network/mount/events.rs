use std::io;

use stilra_dbus::{Connection, Kind, Message, Value};
use stilra_sys::time::monotonic_ns;

use super::{BUS, DAEMON, Event, FUSE_NS, MountService, Phase, RETRY_NS, errors, protocol, trace};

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
        let expected_sender = message.sender.as_deref() == Some(sender)
            || message.kind == Kind::Error && message.sender.as_deref() == Some(BUS);
        if message.reply_serial != Some(serial) || !expected_sender {
            return Ok(None);
        }
        match active.phase {
            Phase::FindOwner(_) => self.find_owner(bus, message),
            Phase::Activate(_) => self.activated(bus, message),
            Phase::Owner(_) => self.owner(bus, message),
            Phase::Mount(_) => {
                if message.kind == Kind::Error && !errors::already_mounted(message) {
                    return self.fail(bus, errors::remote(message));
                }
                if let Some(authentication) = active.authentication.take() {
                    trace(active.request, "authentication", "cancelled");
                    super::auth::abort(bus, &authentication.call)?;
                }
                trace(active.request, "mount", "completed");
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
            trace(
                self.active.as_ref().unwrap().request,
                "activate",
                "requested",
            );
            return Ok(None);
        }
        self.owner(bus, message)
    }

    fn activated(&mut self, bus: &mut Connection, message: &Message) -> io::Result<Option<Event>> {
        // Activation metadata can be absent while the daemon already owns its
        // name. Resolve once after either activation result; never retry activation.
        if message.kind == Kind::Error {
            let error = errors::remote(message);
            stilra_log::debug!(
                "network",
                request = self.active.as_ref().unwrap().request,
                phase = "activate",
                error_kind = error.kind(),
                reason = errors::reason(&error),
                "Checking GVfs owner after activation failed"
            );
        }
        let serial = bus.send(Message::bus(
            "GetNameOwner",
            vec![Value::String(DAEMON.into())],
        ))?;
        self.active.as_mut().unwrap().phase = Phase::Owner(serial);
        Ok(None)
    }

    fn owner(&mut self, bus: &mut Connection, message: &Message) -> io::Result<Option<Event>> {
        if message.kind == Kind::Error {
            return self.fail(bus, errors::remote(message));
        }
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
        trace(active.request, "mount", "requested");
        Ok(None)
    }

    fn resolved(&mut self, bus: &mut Connection, message: &Message) -> io::Result<Option<Event>> {
        let active = self.active.as_mut().unwrap();
        let result = if message.kind == Kind::Return {
            protocol::mounted(&message.body, &active.location)
        } else {
            Err(errors::remote(message))
        };
        match result {
            Ok(path) => {
                let active = self.active.take().unwrap();
                trace(active.request, "lookup", "ready");
                Ok(Some(Event::Ready {
                    request: active.request,
                    location: active.location,
                    path,
                }))
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                if !active.fuse_pending {
                    trace(active.request, "lookup", "waiting_for_fuse");
                }
                active.fuse_pending = true;
                active.phase = Phase::Delay(monotonic_ns().saturating_add(RETRY_NS));
                Ok(None)
            }
            Err(error) => self.fail(bus, error),
        }
    }
}
