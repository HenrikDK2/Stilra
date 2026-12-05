//! BlueZ adapter, discovery and pairing over a caller-owned system bus.
#![forbid(unsafe_code)]

mod agent;
mod events;
mod model;

pub use agent::PairingPrompt;
pub use model::{Device, DeviceAction, Snapshot};

use agent::Agent;
use std::io;
use stilra_dbus::{Connection, Message, ReplyTracker, Value, object_manager::ObjectMirror};

const ADAPTER: &str = "org.bluez.Adapter1";
const DEVICE: &str = "org.bluez.Device1";

enum Pending {
    Properties(String, String),
    Command,
    RegisterAgent,
    Pair,
    Discovery(bool, String),
}

/// BlueZ client. Dispatch messages in receive order on the attached bus.
///
/// ```no_run
/// # fn main() -> std::io::Result<()> {
/// let mut bus = stilra_dbus::Connection::system()?;
/// let bluetooth = stilra_bluetooth::Bluetooth::attach(&mut bus)?;
/// assert!(bluetooth.current().is_none());
/// # Ok(())
/// # }
/// ```
pub struct Bluetooth {
    mirror: ObjectMirror,
    bluetooth_agent: Agent,
    agent_path: String,
    pending: ReplyTracker<Pending>,
    last_error: Option<String>,
}

impl Bluetooth {
    pub fn attach(bus: &mut Connection) -> io::Result<Self> {
        Self::builder().attach(bus)
    }

    pub fn builder() -> BluetoothBuilder<'static> {
        BluetoothBuilder {
            agent_path: "/org/stilra/Bluetooth/Agent",
        }
    }

    pub fn take_error(&mut self) -> Option<String> {
        self.last_error.take()
    }

    fn owner(&self) -> io::Result<&str> {
        self.mirror.owner().ok_or_else(unavailable)
    }
}

/// Choose the BlueZ pairing agent object path before attaching.
///
/// ```no_run
/// # fn main() -> std::io::Result<()> {
/// let mut bus = stilra_dbus::Connection::system()?;
/// let bluetooth = stilra_bluetooth::Bluetooth::builder()
///     .agent_path("/org/example/Bluetooth/Agent")
///     .attach(&mut bus)?;
/// # Ok(())
/// # }
/// ```
pub struct BluetoothBuilder<'a> {
    agent_path: &'a str,
}

impl BluetoothBuilder<'_> {
    pub fn agent_path(self, agent_path: &str) -> BluetoothBuilder<'_> {
        BluetoothBuilder { agent_path }
    }

    pub fn attach(self, bus: &mut Connection) -> io::Result<Bluetooth> {
        Ok(Bluetooth {
            mirror: ObjectMirror::watch(bus, "org.bluez", "/")?,
            bluetooth_agent: Agent::default(),
            agent_path: self.agent_path.into(),
            pending: ReplyTracker::default(),
            last_error: None,
        })
    }
}

fn unavailable() -> io::Error {
    io::Error::new(io::ErrorKind::NotConnected, "service unavailable")
}

impl Bluetooth {
    pub(crate) fn sync_discovery(&mut self) {
        if self
            .bluetooth_agent
            .discovery
            .as_deref()
            .is_some_and(|path| {
                !self
                    .current()
                    .is_some_and(|adapter| adapter.powered && adapter.adapter == path)
            })
        {
            self.bluetooth_agent.discovery = None;
        }
    }

    /// Borrow the first adapter and its devices.
    pub fn current(&self) -> Option<Snapshot<'_>> {
        let objects = self.mirror.objects();
        let (adapter, props) = objects.all(ADAPTER).next()?;

        Some(Snapshot {
            adapter,
            powered: props.flag("Powered")?,
            discovering: self.bluetooth_agent.discovery.as_deref() == Some(adapter),
            objects,
        })
    }

    pub fn toggle_power(&mut self, bus: &mut Connection) -> io::Result<()> {
        let state = self.current().ok_or_else(unavailable)?;
        let path = state.adapter.to_owned();
        let powered = !state.powered;

        self.set_bool(bus, &path, ADAPTER, "Powered", powered)
    }

    pub fn set_discovery(&mut self, bus: &mut Connection, start: bool) -> io::Result<()> {
        let state = self
            .current()
            .filter(|adapter| adapter.powered)
            .ok_or_else(unavailable)?;
        let adapter = state.adapter.to_owned();

        if self
            .pending
            .values()
            .any(|pending| matches!(pending, Pending::Discovery(..)))
            || state.discovering == start
        {
            return Ok(());
        }

        let member = if start {
            "StartDiscovery"
        } else {
            "StopDiscovery"
        };
        let call = self.bluez_call(&adapter, ADAPTER, member, vec![])?;

        self.pending
            .call(bus, call, Pending::Discovery(start, adapter))
    }

    pub fn device_action(
        &mut self,
        bus: &mut Connection,
        path: &str,
        action: DeviceAction,
    ) -> io::Result<()> {
        let adapter = self
            .current()
            .filter(|adapter| adapter.powered)
            .ok_or_else(unavailable)?;
        let device = adapter
            .devices()
            .find(|device| device.path == path)
            .ok_or_else(unavailable)?;

        let member = match action {
            DeviceAction::Pair if !device.paired => return self.pair_device(bus, path),
            DeviceAction::Connect if device.paired && !device.connected => "Connect",
            DeviceAction::Disconnect if device.connected => "Disconnect",
            DeviceAction::Trust(trusted) if device.paired => {
                return self.set_bool(bus, path, DEVICE, "Trusted", trusted);
            }
            _ => return Ok(()),
        };

        let call = self.bluez_call(path, DEVICE, member, vec![])?;

        self.pending.call(bus, call, Pending::Command)
    }

    fn set_bool(
        &mut self,
        bus: &mut Connection,
        path: &str,
        interface: &str,
        key: &str,
        value: bool,
    ) -> io::Result<()> {
        let msg =
            stilra_dbus::Proxy::new(path, interface).set(self.owner()?, key, Value::Bool(value));
        self.pending.call(bus, msg, Pending::Command)
    }

    fn bluez_call(
        &self,
        path: &str,
        interface: &str,
        member: &str,
        body: Vec<Value>,
    ) -> io::Result<Message> {
        Ok(stilra_dbus::Proxy::new(path, interface).call(self.owner()?, member, body))
    }
}

impl stilra_dbus::Service for Bluetooth {
    type Event = bool;

    fn attach_bus(bus: &mut Connection) -> io::Result<Self> {
        Self::attach(bus)
    }

    fn on_message(
        &mut self,
        bus: &mut Connection,
        message: &mut Message,
    ) -> io::Result<Self::Event> {
        if message.kind == stilra_dbus::Kind::Call {
            self.dispatch_agent_call(bus, message)
        } else {
            self.dispatch(bus, message)
        }
    }
}
