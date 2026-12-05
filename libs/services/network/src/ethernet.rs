//! Wired link details NetworkManager reports: interface, speed, MAC and IPv4 setup.

use super::{NM, Network, Pending, ROOT, Snapshot, WIRED, unavailable};
use std::io;
use stilra_dbus::{Connection, Value, object_manager::Properties};

const DEVICE: &str = "org.freedesktop.NetworkManager.Device";
const IP4: &str = "org.freedesktop.NetworkManager.IP4Config";

/// Details of the wired device selected by the Ethernet control.
///
/// ```
/// fn speed(link: &stilra_network::Ethernet<'_>) -> Option<u32> {
///     link.speed
/// }
/// ```
pub struct Ethernet<'a> {
    pub interface: &'a str,
    pub connected: bool,
    /// Link speed in Mb/s.
    pub speed: Option<u32>,
    pub mac: Option<&'a str>,
    /// IPv4 address with prefix length, such as `192.168.1.20/24`.
    pub address: Option<String>,
    pub gateway: Option<&'a str>,
    pub dns: Vec<&'a str>,
}

impl<'a> Snapshot<'a> {
    pub(super) fn wired_active(&self, path: &str) -> Option<&'a str> {
        self.objects
            .get(path, DEVICE)?
            .string("ActiveConnection")
            .filter(|active| *active != "/")
    }

    pub(super) fn wired_device(&self) -> Option<(&'a str, &'a Properties)> {
        self.objects.all(WIRED).max_by_key(|(path, wired)| {
            (
                self.wired_active(path).is_some(),
                wired.flag("Carrier") == Some(true),
            )
        })
    }

    /// Details of the wired device; None when no wired device exists.
    pub fn ethernet(&self) -> Option<Ethernet<'a>> {
        let objects = self.objects;
        let (path, wired) = self.wired_device()?;
        let device = objects.get(path, DEVICE);
        let config = device
            .and_then(|device| device.string("Ip4Config"))
            .and_then(|config| objects.get(config, IP4));

        Some(Ethernet {
            interface: device.and_then(|device| device.string("Interface"))?,
            connected: self.wired_active(path).is_some(),
            speed: wired.number("Speed").filter(|speed| *speed > 0),
            mac: wired.string("HwAddress"),
            address: config
                .and_then(|config| config.get("AddressData"))
                .and_then(first_address),
            gateway: config
                .and_then(|config| config.string("Gateway"))
                .filter(|gateway| !gateway.is_empty()),
            dns: config
                .and_then(|config| config.get("NameserverData"))
                .map(addresses)
                .unwrap_or_default(),
        })
    }
}

impl Network {
    /// Toggles the wired device preferred for Ethernet. NetworkManager selects a
    /// compatible profile when activating the device.
    pub fn toggle_ethernet(&mut self, bus: &mut Connection) -> io::Result<()> {
        let network = self.current().ok_or_else(unavailable)?;
        let (device, _) = network.wired_device().ok_or_else(unavailable)?;

        let (member, body) = if let Some(active) = network.wired_active(device) {
            ("DeactivateConnection", vec![Value::Path(active.into())])
        } else {
            (
                "ActivateConnection",
                vec![
                    Value::Path("/".into()),
                    Value::Path(device.into()),
                    Value::Path("/".into()),
                ],
            )
        };
        let message = stilra_dbus::Proxy::new(ROOT, NM).call(self.owner()?, member, body);

        self.pending.call(bus, message, Pending::Command)
    }
}

/// Value of key `name` in one `a{sv}` item, without its variant wrapper.
fn field<'v>(item: &'v Value, name: &str) -> Option<&'v Value> {
    let Value::Array(_, entries) = item else {
        return None;
    };

    entries.iter().find_map(|entry| {
        let Value::Entry(key, value) = entry else {
            return None;
        };

        if !matches!(&**key, Value::String(key) if key == name) {
            return None;
        }

        match &**value {
            Value::Variant(inner) => Some(&**inner),
            other => Some(other),
        }
    })
}

/// The `address` strings of an `aa{sv}` list.
fn addresses(list: &Value) -> Vec<&str> {
    let Value::Array(_, items) = list else {
        return Vec::new();
    };

    items
        .iter()
        .filter_map(|item| match field(item, "address")? {
            Value::String(address) => Some(address.as_str()),
            _ => None,
        })
        .collect()
}

/// `address/prefix` of the first entry of `AddressData`.
fn first_address(list: &Value) -> Option<String> {
    let Value::Array(_, items) = list else {
        return None;
    };

    let item = items.first()?;
    let Value::String(address) = field(item, "address")? else {
        return None;
    };

    match field(item, "prefix") {
        Some(Value::U32(prefix)) => Some(format!("{address}/{prefix}")),
        _ => Some(address.clone()),
    }
}
