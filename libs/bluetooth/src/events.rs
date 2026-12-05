use super::{Bluetooth, Pending};
use std::io;
use stilra_dbus::{
    Connection, Kind, Message, Value,
    object_manager::{ObjectChange, PROPS},
};

const BROKER: &str = "org.freedesktop.DBus";

impl Bluetooth {
    /// Apply a signal or reply. Route incoming calls through `dispatch_agent_call`.
    pub fn dispatch(&mut self, bus: &mut Connection, msg: &mut Message) -> io::Result<bool> {
        let generation = self.mirror.generation();
        let mut followups = Vec::new();
        let handled = self.mirror.dispatch(bus, msg, |change, _| {
            if let ObjectChange::Properties {
                path,
                interface,
                invalidated: true,
            } = change
            {
                followups.push((path.to_owned(), interface.to_owned()));
            }
        })?;

        if self.mirror.generation() != generation {
            self.pending.clear();
            self.bluetooth_agent = Default::default();
        } else if handled {
            for (path, interface) in followups {
                let call = self.bluez_call(
                    &path,
                    PROPS,
                    "GetAll",
                    vec![Value::String(interface.clone())],
                )?;
                self.send(bus, call, Pending::Properties(path, interface))?;
            }

            if msg.kind == Kind::Error {
                self.last_error = msg.error_name.take();
            }

            self.sync_discovery();
        } else if matches!(msg.kind, Kind::Return | Kind::Error) {
            return self.reply(bus, msg);
        }

        Ok(handled)
    }

    fn reply(&mut self, bus: &mut Connection, msg: &mut Message) -> io::Result<bool> {
        let Some(serial) = msg.reply_serial else {
            return Ok(false);
        };

        let success = msg.kind == Kind::Return;
        let sender = msg.sender.as_deref();
        let trusted = self.owner().is_ok_and(|owner| sender == Some(owner))
            || !success && sender == Some(BROKER);
        if !trusted {
            return Ok(false);
        }

        let Some(pending) = self.pending.remove(&serial) else {
            return Ok(false);
        };

        if !success {
            self.last_error = msg.error_name.take();
        }

        match pending {
            Pending::RegisterAgent | Pending::Pair | Pending::Discovery(..) => {
                self.bluetooth_reply(bus, pending, success)?;
            }
            Pending::Command => return Ok(!success),
            Pending::Properties(path, interface) if success => {
                if let Some(value) = msg.body.pop() {
                    self.mirror.replace_properties(path, interface, value);
                }
            }
            Pending::Properties(..) => {}
        }

        Ok(true)
    }
}
