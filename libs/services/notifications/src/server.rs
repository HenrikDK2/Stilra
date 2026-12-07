use crate::notifications::{CloseReason, NAME, NO_REPLY_EXPECTED_FLAG, Notifications, PATH};
use crate::{Change, HISTORY_INTERFACE, HISTORY_PATH};
use std::io;
use std::time::Instant;
use stilra_dbus::{Connection, DO_NOT_QUEUE, Kind, Message, OwnedName, Ownership, Value, own_name};

/// One session's notification server, driven by its owner's D-Bus readiness loop.
pub struct Server {
    name: OwnedName,
    history: Notifications,
}

impl Server {
    pub fn attach(bus: &mut Connection) -> io::Result<Self> {
        Ok(Self {
            name: own_name(bus, NAME, DO_NOT_QUEUE)?,
            history: Notifications::default(),
        })
    }

    pub fn history(&self) -> &Notifications {
        &self.history
    }

    pub fn set_policy(&mut self, policy: crate::Policy) {
        self.history.policy = policy;
    }

    pub fn publish(&self, bus: &mut Connection) -> io::Result<()> {
        if self.name.owned() {
            self.changed(bus)?;
        }

        Ok(())
    }

    pub fn backend_close(&mut self, bus: &mut Connection, id: u32, reason: u32) -> io::Result<()> {
        let reason = match reason {
            1 => CloseReason::Expired,
            2 => CloseReason::Dismissed,
            3 => CloseReason::ClosedByCall,
            _ => CloseReason::Undefined,
        };

        if let Some(signal) = self.history.close(id, reason) {
            bus.send(signal)?;
            self.changed(bus)?;
        }

        Ok(())
    }

    pub fn action(
        &mut self,
        bus: &mut Connection,
        id: u32,
        key: &str,
        reply: Option<&str>,
    ) -> io::Result<()> {
        for signal in self.history.action(id, key, reply) {
            bus.send(signal)?;
        }

        self.publish(bus)
    }

    pub fn dismiss(&mut self, bus: &mut Connection, id: u32) -> io::Result<()> {
        self.backend_close(bus, id, CloseReason::Dismissed as u32)
    }

    pub fn activation_token(&self, bus: &mut Connection, id: u32, token: &str) -> io::Result<()> {
        if token.len() <= 4096
            && let Some(signal) = self.history.activation_token(id, token)
        {
            bus.send(signal)?;
        }

        Ok(())
    }

    pub fn set_dnd(&mut self, dnd: bool) {
        self.history.dnd = dnd;

        if dnd {
            for item in &mut self.history.history {
                item.suppress_popup();
            }
        }
    }

    pub fn hold(&mut self, privacy: bool, interactive: bool) {
        self.history
            .hold_toasts(privacy, interactive, Instant::now());
    }

    pub fn expire(&mut self, bus: &mut Connection, now: Instant) -> io::Result<bool> {
        let ids: Vec<u32> = self
            .history
            .history()
            .iter()
            .filter(|item| {
                self.history
                    .running_deadline(item)
                    .is_some_and(|deadline| deadline <= now)
            })
            .map(|item| item.id)
            .collect();

        for id in &ids {
            if let Some(signal) = self.history.close(*id, CloseReason::Expired) {
                bus.send(signal)?;
            }
        }

        if !ids.is_empty() {
            self.changed(bus)?;
        }

        Ok(!ids.is_empty())
    }

    fn changed(&self, bus: &mut Connection) -> io::Result<()> {
        bus.send(Message::signal(
            HISTORY_PATH,
            HISTORY_INTERFACE,
            "Changed",
            vec![],
        ))?;
        Ok(())
    }

    pub fn dispatch(&mut self, bus: &mut Connection, message: &Message) -> io::Result<Vec<Change>> {
        if let Some(ownership) = self.name.handle(message) {
            if ownership != Ownership::Acquired {
                return Err(io::ErrorKind::AddrInUse.into());
            }

            self.history.available = true;
        }

        let mut changes = Vec::new();

        if !self.name.owned() || message.kind != Kind::Call {
            return Ok(changes);
        }

        let responses = match (message.path.as_deref(), message.interface.as_deref()) {
            (Some(PATH), None | Some(NAME)) => self.history.handle(message, &mut changes),
            (Some(HISTORY_PATH), Some(HISTORY_INTERFACE)) => self.control(message, &mut changes),
            _ => return Ok(changes),
        };

        for response in responses {
            bus.send(response)?;
        }

        if changes.contains(&Change::Notifications) {
            self.changed(bus)?;
        }

        Ok(changes)
    }

    fn control(&mut self, message: &Message, changes: &mut Vec<Change>) -> Vec<Message> {
        let mut responses = Vec::new();

        match (message.member.as_deref(), message.body.as_slice()) {
            (Some("Snapshot"), []) => return vec![message.reply(self.history.snapshot())],
            (Some("SetDnd"), [Value::Bool(dnd)]) => self.set_dnd(*dnd),
            (Some("Dismiss"), [Value::U32(id)]) => responses.extend(self.history.mark_read(*id)),
            (Some("Invoke"), [Value::U32(id), Value::String(key)]) => {
                responses.extend(self.history.action(*id, key, None));
            }
            (Some("Reply"), [Value::U32(id), Value::String(text)]) => {
                responses.extend(self.history.action(*id, "inline-reply", Some(text)));
            }
            _ => {
                return vec![message.error(
                    "org.freedesktop.DBus.Error.UnknownMethod",
                    "Unknown history method",
                )];
            }
        }

        if message.flags & NO_REPLY_EXPECTED_FLAG == 0 {
            responses.push(message.reply(vec![]));
        }

        changes.push(Change::Notifications);

        responses
    }
}
