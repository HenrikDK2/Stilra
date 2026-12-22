use crate::notifications::{CloseReason, NAME, NO_REPLY_EXPECTED_FLAG, Notifications, PATH};
use crate::{Change, HISTORY_INTERFACE, HISTORY_NAME, HISTORY_PATH};
use std::io;
use std::time::Instant;
use stilra_dbus::{
    Connection, DO_NOT_QUEUE, Kind, Message, NameWatch, OwnedName, Ownership, REPLACE_EXISTING,
    Value, own_name,
};

/// How the server stands with the notification bus name; see [`Server::claim_event`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Claim {
    /// The name is ours: notifications are served.
    Serving,
    /// Another daemon owns the name and does not allow replacement. The request stays queued:
    /// the server takes the name over when that daemon lets go.
    Waiting { owner: String },
    /// The owner is another Stilra notification daemon: this one has nothing to do.
    Duplicate { owner: String },
    /// The name was taken away while serving.
    Lost,
}

/// One session's notification server, driven by its owner's D-Bus readiness loop.
pub struct Server {
    name: OwnedName,
    /// Private history name, taken with the public one; sandboxes cannot reach it.
    history_name: Option<OwnedName>,
    history: Notifications,
    /// Follows the current owner while the request waits in the queue.
    watch: Option<NameWatch>,
    /// History `Snapshot` probe sent to that owner: only a Stilra daemon answers it.
    probe: Option<u32>,
    claim: Option<Claim>,
}

impl Server {
    /// Requests the name, replacing an owner that allows it and queueing behind one that does
    /// not. Never replaceable itself, so a second Stilra daemon queues instead of stealing it.
    pub fn attach(bus: &mut Connection) -> io::Result<Self> {
        Ok(Self {
            name: own_name(bus, NAME, REPLACE_EXISTING)?,
            history_name: None,
            history: Notifications::default(),
            watch: None,
            probe: None,
            claim: None,
        })
    }

    /// The next change in how the server stands with the name, once.
    pub fn claim_event(&mut self) -> Option<Claim> {
        self.claim.take()
    }

    fn claim_progress(&mut self, bus: &mut Connection, message: &Message) -> io::Result<()> {
        let change = match &mut self.watch {
            Some(watch) => watch.handle(bus, message)?,
            None => None,
        };

        // Serving starts once the private history name is ours too: without it nothing
        // could read or act on the history.
        match self
            .history_name
            .as_mut()
            .and_then(|history_name| history_name.handle(message))
        {
            Some(Ownership::Acquired) => {
                self.history.available = true;
                self.claim = Some(Claim::Serving);
            }
            Some(Ownership::Denied | Ownership::Lost) => {
                stilra_log::warn!(
                    "notifications",
                    name = HISTORY_NAME,
                    "history name unavailable"
                );
                self.history.available = false;
                self.claim = Some(Claim::Lost);
            }
            None => {}
        }

        match self.name.handle(message) {
            Some(Ownership::Acquired) => {
                self.history_name = Some(own_name(bus, HISTORY_NAME, DO_NOT_QUEUE)?);
                self.watch = None;
                self.probe = None;
            }
            Some(Ownership::Denied) if self.name.queued() => {
                self.watch = Some(NameWatch::name(bus, NAME)?);
            }
            Some(Ownership::Denied | Ownership::Lost) => {
                self.history.available = false;
                self.claim = Some(Claim::Lost);
            }
            None => {}
        }

        if change.and_then(|change| change.owner).is_some() {
            self.probe = Some(bus.send(Message::call(
                HISTORY_NAME,
                HISTORY_PATH,
                HISTORY_INTERFACE,
                "Snapshot",
                vec![],
            ))?);
        }

        let owner = self.watch.as_ref().and_then(|watch| watch.owner(NAME));

        // The daemon holds both names, so only its answer names it a Stilra one. An error may
        // come from the bus: nobody owns the history name.
        if self.probe.is_some()
            && message.reply_serial == self.probe
            && (message.kind == Kind::Error
                || message.kind == Kind::Return && message.sender.as_deref() == owner)
        {
            let owner = owner.unwrap_or_default().to_owned();
            self.probe = None;

            self.claim = Some(if message.kind == Kind::Return {
                Claim::Duplicate { owner }
            } else {
                Claim::Waiting { owner }
            });
        }

        Ok(())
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
            .hold_toasts(privacy, interactive, stilra_sys::time::instant());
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
        self.claim_progress(bus, message)?;

        let mut changes = Vec::new();

        if !self.name.owned() || message.kind != Kind::Call {
            return Ok(changes);
        }

        let responses = match (message.path.as_deref(), message.interface.as_deref()) {
            (Some(PATH), None | Some(NAME)) => self.history.handle(message, &mut changes),
            (Some(HISTORY_PATH), Some(HISTORY_INTERFACE)) => {
                if message.destination.as_deref() == Some(HISTORY_NAME) {
                    self.control(message, &mut changes)
                } else {
                    // Sent to the public name or our unique name, which a sandbox may reach.
                    vec![message.error(
                        "org.freedesktop.DBus.Error.AccessDenied",
                        "History is served on the private name only",
                    )]
                }
            }
            // Callers such as gdbus introspect first and wait seconds for the answer.
            _ if message.flags & NO_REPLY_EXPECTED_FLAG == 0 => vec![message.error(
                "org.freedesktop.DBus.Error.UnknownInterface",
                "No such interface on this object",
            )],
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
