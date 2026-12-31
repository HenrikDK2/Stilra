//! Hear about ZeroTier's systemd unit starting or stopping, so the tray mark
//! stays right with no polling and no process. One system-bus match per unit
//! path: the bus daemon drops every other unit's signals before they reach
//! this process. A change is answered by reading that unit's properties over
//! the same connection.

#![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

use std::{collections::HashMap, io, sync::Arc};

use stilra_dbus::{BusReady, DictSv, Kind, Message, Proxy, ReconnectingBus, ServiceBus, Value};
use stilra_sys::event::Poll;

const SYSTEMD: &str = "org.freedesktop.systemd1";
const UNIT: &str = "org.freedesktop.systemd1.Unit";
/// Unit names and the object paths systemd gives them.
pub(super) const UNITS: [(&str, &str); 2] = [
    (
        "zerotierone.service",
        "/org/freedesktop/systemd1/unit/zerotierone_2eservice",
    ),
    (
        "zerotier-one.service",
        "/org/freedesktop/systemd1/unit/zerotier_2done_2eservice",
    ),
];

pub(super) struct Units {
    bus: ReconnectingBus,
    asked: HashMap<u32, &'static str>,
}

/// One unit's properties as `systemctl show` lines, ready for `service()`.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct State {
    pub unit: &'static str,
    pub properties: String,
}

fn rule(path: &str) -> String {
    format!(
        "type='signal',sender='{SYSTEMD}',interface='org.freedesktop.DBus.Properties',member='PropertiesChanged',path='{path}'"
    )
}

impl Units {
    /// Connect to the system bus. An unreachable bus is not an error: the
    /// socket is watched and the subscription is made when it appears.
    pub(super) fn system(poll: Arc<Poll>, token: u64) -> io::Result<Self> {
        Self::with(ReconnectingBus::prepare(ServiceBus::System, poll, token)?)
    }

    pub(super) fn with(bus: ReconnectingBus) -> io::Result<Self> {
        let mut units = Self {
            bus,
            asked: HashMap::new(),
        };
        if units.bus.start()? {
            units.subscribe()?;
        }
        Ok(units)
    }

    /// Handle readiness. Returns the unit states read after a change, or after
    /// the bus was lost and regained, when changes may have gone unseen.
    pub(super) fn ready(&mut self) -> io::Result<Vec<State>> {
        let _stall = stilra_log::StallGuard::start("zerotier-units", "dbus_ready", 250);
        let mut states = Vec::new();
        match self.bus.ready()? {
            BusReady::Messages(messages) => {
                for message in &messages {
                    if let Some(path) = changed(message) {
                        self.ask(path)?;
                    } else if let Some(state) = self.answer(message) {
                        states.push(state);
                    }
                }
            }
            BusReady::Reconnected => {
                self.subscribe()?;
                for (_, path) in UNITS {
                    self.ask(path)?;
                }
            }
            BusReady::Disconnected(_) => {
                self.asked.clear();
                self.bus.recover()?;
            }
            BusReady::Idle => {}
        }
        Ok(states)
    }

    fn ask(&mut self, path: &str) -> io::Result<()> {
        let Some((unit, path)) = UNITS.iter().find(|(_, p)| *p == path).copied() else {
            return Ok(());
        };
        let call = Proxy::new(path, UNIT).get_all(SYSTEMD);
        let serial = self.bus.command(|connection| connection.send(call))?;
        // A peer that never answers must not grow this without bound.
        if self.asked.len() >= 16 {
            self.asked.clear();
        }
        self.asked.insert(serial, unit);
        Ok(())
    }

    fn answer(&mut self, message: &Message) -> Option<State> {
        let unit = self.asked.remove(&message.reply_serial?)?;
        (message.kind == Kind::Return).then_some(())?;
        Some(State {
            unit,
            properties: properties(message.body.first()?)?,
        })
    }

    /// systemd only emits unit signals while some client is subscribed.
    fn subscribe(&mut self) -> io::Result<()> {
        let _stall = stilra_log::StallGuard::start("zerotier-units", "dbus_subscribe", 250);
        self.bus.command(|connection| {
            for (_, path) in UNITS {
                connection.add_match(&rule(path))?;
            }
            connection.send(Message::call(
                SYSTEMD,
                "/org/freedesktop/systemd1",
                "org.freedesktop.systemd1.Manager",
                "Subscribe",
                Vec::new(),
            ))?;
            Ok(())
        })
    }
}

/// The unit path of a ZeroTier `PropertiesChanged` signal.
fn changed(message: &Message) -> Option<&str> {
    let path = message.path.as_deref()?;
    (message.kind == Kind::Signal
        && message.member.as_deref() == Some("PropertiesChanged")
        && UNITS.iter().any(|(_, p)| *p == path))
    .then_some(path)
}

fn properties(dict: &Value) -> Option<String> {
    let dict = DictSv::new(dict)?;
    let text = |key| match dict.get(key) {
        Some(Value::String(text)) => Some(text.as_str()),
        _ => None,
    };
    let load = text("LoadState")?;
    let file = text("UnitFileState").unwrap_or("");
    let active = text("ActiveState")?;

    let mut out = String::with_capacity(64 + load.len() + file.len() + active.len());
    out.push_str("LoadState=");
    out.push_str(load);
    out.push_str("\nUnitFileState=");
    out.push_str(file);
    out.push_str("\nActiveState=");
    out.push_str(active);
    out.push_str("\nWantedBy=");
    if let Some(Value::Array(_, items)) = dict.get("WantedBy") {
        let mut first = true;
        for item in items {
            if let Value::String(name) = item {
                if !first {
                    out.push(' ');
                }

                out.push_str(name);
                first = false;
            }
        }
    }

    out.push('\n');
    Some(out)
}

#[cfg(test)]
mod tests;
