//! Wired link details NetworkManager reports: interface, speed, MAC and IPv4 setup.

use super::{Network, WIRED};
use stilra_dbus::Value;

const DEVICE: &str = "org.freedesktop.NetworkManager.Device";
const IP4: &str = "org.freedesktop.NetworkManager.IP4Config";

/// The wired device that has a cable, or the first wired device.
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

impl<'a> Network<'a> {
    /// Details of the wired device; None when no wired device exists.
    pub fn ethernet(&self) -> Option<Ethernet<'a>> {
        let objects = self.objects;
        let carrier = |(_, wired): &(&str, &crate::objects::Properties)| wired.flag("Carrier");
        let mut devices = objects.all(WIRED);
        let first = devices.next()?;
        let (path, wired) = std::iter::once(first)
            .chain(devices)
            .find(|device| carrier(device) == Some(true))
            .unwrap_or(first);
        let device = objects.get(path, DEVICE);
        let config = device
            .and_then(|device| device.string("Ip4Config"))
            .and_then(|config| objects.get(config, IP4));

        Some(Ethernet {
            interface: device.and_then(|device| device.string("Interface"))?,
            connected: wired.flag("Carrier") == Some(true),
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
