mod agent;

pub(crate) use agent::Agent;
pub use agent::PairingPrompt;

use crate::{Change, Pending, System, objects::Objects, unavailable};
use std::io;
use stilra_dbus::{Message, Value};

const ADAPTER: &str = "org.bluez.Adapter1";
const DEVICE: &str = "org.bluez.Device1";

/// First Bluetooth adapter and the devices known to the bus.
pub struct Bluetooth<'a> {
    /// Object path of the adapter.
    pub adapter: &'a str,
    pub powered: bool,
    pub discovering: bool,
    objects: &'a Objects,
}

/// One device belonging to the displayed adapter.
pub struct Device<'a> {
    pub path: &'a str,
    pub name: &'a str,
    pub paired: bool,
    pub connected: bool,
    pub trusted: bool,
}

/// An action available in the Bluetooth card.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DeviceAction {
    Pair,
    Connect,
    Disconnect,
    Trust(bool),
}

impl Bluetooth<'_> {
    pub fn devices(&self) -> impl Iterator<Item = Device<'_>> {
        self.objects.all(DEVICE).filter_map(|(path, props)| {
            if props.string("Adapter") != Some(self.adapter) {
                return None;
            }

            Some(Device {
                path,
                name: props
                    .string("Alias")
                    .or_else(|| props.string("Name"))
                    .or_else(|| props.string("Address"))
                    .unwrap_or(path),
                paired: props.flag("Paired") == Some(true),
                connected: props.flag("Connected") == Some(true),
                trusted: props.flag("Trusted") == Some(true),
            })
        })
    }

    pub fn connected_devices(&self) -> impl Iterator<Item = &str> {
        self.objects
            .all(DEVICE)
            .filter(|(_, props)| {
                props.flag("Connected") == Some(true)
                    && props.string("Adapter") == Some(self.adapter)
            })
            .filter_map(|(_, props)| props.string("Alias").or_else(|| props.string("Name")))
    }
}

impl System {
    pub(crate) fn sync_discovery(&mut self) {
        if self
            .bluetooth_agent
            .discovery
            .as_deref()
            .is_some_and(|path| {
                !self
                    .bluetooth()
                    .is_some_and(|adapter| adapter.powered && adapter.adapter == path)
            })
        {
            self.bluetooth_agent.discovery = None;
        }
    }

    pub fn bluetooth(&self) -> Option<Bluetooth<'_>> {
        let objects = self.objects(Change::Bluetooth);
        let (adapter, props) = objects.all(ADAPTER).next()?;

        Some(Bluetooth {
            adapter,
            powered: props.flag("Powered")?,
            discovering: self.bluetooth_agent.discovery.as_deref() == Some(adapter),
            objects,
        })
    }

    pub fn toggle_bluetooth(&mut self) -> io::Result<()> {
        let state = self.bluetooth().ok_or_else(crate::unavailable)?;
        let path = state.adapter.to_owned();
        let powered = !state.powered;

        self.set_bool(Change::Bluetooth, &path, ADAPTER, "Powered", powered)
    }

    pub fn bluetooth_discovery(&mut self, start: bool) -> io::Result<()> {
        let state = self
            .bluetooth()
            .filter(|adapter| adapter.powered)
            .ok_or_else(unavailable)?;
        let adapter = state.adapter.to_owned();

        if self
            .pending
            .values()
            .any(|(_, pending)| matches!(pending, Pending::Discovery(..)))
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

        self.send(Change::Bluetooth, call, Pending::Discovery(start, adapter))
    }

    pub fn bluetooth_device(&mut self, path: &str, action: DeviceAction) -> io::Result<()> {
        let adapter = self
            .bluetooth()
            .filter(|adapter| adapter.powered)
            .ok_or_else(unavailable)?;
        let device = adapter
            .devices()
            .find(|device| device.path == path)
            .ok_or_else(unavailable)?;

        let member = match action {
            DeviceAction::Pair if !device.paired => return self.pair_device(path),
            DeviceAction::Connect if device.paired && !device.connected => "Connect",
            DeviceAction::Disconnect if device.connected => "Disconnect",
            DeviceAction::Trust(trusted) if device.paired => {
                return self.set_bool(Change::Bluetooth, path, DEVICE, "Trusted", trusted);
            }
            _ => return Ok(()),
        };

        let call = self.bluez_call(path, DEVICE, member, vec![])?;

        self.send(Change::Bluetooth, call, Pending::Command)
    }

    fn bluez_call(
        &self,
        path: &str,
        interface: &str,
        member: &str,
        body: Vec<Value>,
    ) -> io::Result<Message> {
        Ok(Message::call(
            self.owner(Change::Bluetooth)?,
            path,
            interface,
            member,
            body,
        ))
    }
}
