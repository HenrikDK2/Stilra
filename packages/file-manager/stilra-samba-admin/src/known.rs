//! What this computer learned about devices that tried a share: the name a
//! LAN device announces, when it was last seen and from which address.
//! Root-only, beside the pins and under their lock; owners read their
//! devices in their view. For display only, never for decisions.
use std::{collections::BTreeMap, net::IpAddr};
use stilra_json::{Dict, Style, Value, dumps, parse};

use super::devices::{Device, MAX_DEVICES};

pub const KNOWN: &str = "/var/lib/stilra-samba/pins/known.json";
/// Last-seen times move in steps of this many seconds, so a busy device
/// does not rewrite state on every connection.
pub const SEEN_STEP: u64 = 60;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Known {
    /// Announced over NetBIOS, Bonjour or LLMNR; a hint only.
    pub name: Option<String>,
    /// Unix seconds of the last connection attempt.
    pub seen: u64,
    /// The address of the last attempt.
    pub address: Option<IpAddr>,
}

pub type KnownDevices = BTreeMap<Device, Known>;

/// The text Files shows for a device: its announced name, else its address.
pub fn label(device: Device, known: Option<&Known>) -> String {
    if let Some(name) = known.and_then(|k| k.name.as_deref()) {
        return name.into();
    }
    match device {
        Device::ZeroTier(node) => format!("{node:010x}"),
        Device::Mac(mac) => super::network::format_mac(&mac).to_ascii_uppercase(),
        Device::Ip(ip) => ip.to_string(),
    }
}

/// Record a sighting from `address`. `true` when the stored state changed.
/// When full, the oldest devices `kept` rejects make room first, so a flood
/// of strangers cannot push out the names of pinned or banned devices.
pub fn saw(
    devices: &mut KnownDevices,
    device: Device,
    address: IpAddr,
    now: u64,
    kept: impl Fn(&Device) -> bool,
) -> bool {
    let entry = devices.entry(device).or_default();
    let fresh = entry.seen != 0 && now < entry.seen.saturating_add(SEEN_STEP);
    if fresh && entry.address == Some(address) {
        return false;
    }
    if !fresh {
        entry.seen = now;
    }
    entry.address = Some(address);
    while devices.len() > MAX_DEVICES {
        let oldest = |only_strangers: bool| {
            devices
                .iter()
                .filter(|(d, _)| **d != device && !(only_strangers && kept(d)))
                .min_by_key(|(_, k)| k.seen)
                .map(|(d, _)| *d)
        };
        let Some(oldest) = oldest(true).or_else(|| oldest(false)) else {
            break;
        };
        devices.remove(&oldest);
    }
    true
}

pub fn to_value(devices: &KnownDevices) -> Option<Value> {
    if devices.len() > MAX_DEVICES {
        return None;
    }
    let mut root = Dict::new();
    for (device, known) in devices {
        let mut row = Dict::new();
        if let Some(name) = &known.name {
            row.insert("name", Value::Str(stilra_announce::clean(name)?));
        }
        row.insert("seen", Value::Int(i64::try_from(known.seen).ok()?));
        if let Some(address) = known.address {
            row.insert("address", Value::Str(address.to_string()));
        }
        root.insert(device.to_string(), Value::Dict(row));
    }
    Some(Value::Dict(root))
}

pub fn from_value(value: &Value) -> Option<KnownDevices> {
    let Value::Dict(root) = value else {
        return None;
    };
    let devices = root
        .iter()
        .map(|(key, row)| {
            let name = match row.get("name") {
                Value::Null => None,
                name => Some(stilra_announce::clean(name.as_str()?)?),
            };
            let seen = u64::try_from(row.get("seen").as_i64()?).ok()?;
            let address = match row.get("address") {
                Value::Null => None,
                address => Some(address.as_str()?.parse().ok()?),
            };
            let known = Known {
                name,
                seen,
                address,
            };
            Some((Device::parse(key.as_str())?, known))
        })
        .collect::<Option<KnownDevices>>()?;
    to_value(&devices)?;
    Some(devices)
}

pub fn encode(devices: &KnownDevices) -> Option<String> {
    Some(dumps(&to_value(devices)?, Style::Indent) + "\n")
}

pub fn decode(bytes: &[u8]) -> Option<KnownDevices> {
    if bytes.is_empty() {
        return Some(KnownDevices::new());
    }
    from_value(&parse(bytes).ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sightings_step_names_round_trip_and_labels_fall_back() {
        let mac = Device::Mac([2, 0, 0, 0, 0, 1]);
        let node = Device::ZeroTier(0x89_e92c_eee5);
        let mut devices = KnownDevices::new();
        let lan: IpAddr = "192.168.1.7".parse().unwrap();
        let zt: IpAddr = "10.147.17.23".parse().unwrap();
        assert!(saw(&mut devices, mac, lan, 1000, |_| false));
        assert!(!saw(&mut devices, mac, lan, 1000 + SEEN_STEP - 1, |_| {
            false
        }));
        assert!(saw(&mut devices, mac, lan, 1000 + SEEN_STEP, |_| false));
        devices.get_mut(&mac).unwrap().name = Some("ANNS-PC".into());
        saw(&mut devices, node, zt, 5, |_| false);
        let text = encode(&devices).unwrap();
        assert_eq!(decode(text.as_bytes()), Some(devices.clone()));
        assert_eq!(label(mac, devices.get(&mac)), "ANNS-PC");
        assert_eq!(label(node, devices.get(&node)), "89e92ceee5");
        assert_eq!(label(mac, None), "02:00:00:00:00:01");
        assert_eq!(
            label(Device::Mac([0xaa, 0, 0, 0, 0, 0xbc]), None),
            "AA:00:00:00:00:BC"
        );
        assert_eq!(devices[&node].address, Some(zt));
        assert!(decode(text.replace("ANNS-PC", "A\u{202e}B").as_bytes()).is_none());
        assert_eq!(decode(b""), Some(KnownDevices::new()));
        assert!(decode(text.replace("10.147.17.23", "10.147.17").as_bytes()).is_none());
    }

    #[test]
    fn a_new_address_is_kept_at_once_and_strangers_make_room_first() {
        let mut devices = KnownDevices::new();
        let pinned = Device::Mac([2, 0, 0, 0, 0, 1]);
        let first: IpAddr = "192.168.1.7".parse().unwrap();
        let second: IpAddr = "192.168.1.8".parse().unwrap();
        assert!(saw(&mut devices, pinned, first, 1000, |_| false));
        assert!(saw(&mut devices, pinned, second, 1001, |_| false));
        assert_eq!(
            (devices[&pinned].seen, devices[&pinned].address),
            (1000, Some(second))
        );
        let kept = |d: &Device| *d == pinned;
        for index in 0..=MAX_DEVICES as u32 {
            let ip = std::net::Ipv4Addr::from(0x0a00_0000 + index).into();
            saw(
                &mut devices,
                Device::Ip(ip),
                ip,
                2000 + u64::from(index),
                kept,
            );
        }
        assert_eq!(devices.len(), MAX_DEVICES);
        assert!(devices.contains_key(&pinned));
        assert!(!devices.contains_key(&Device::Ip("10.0.0.0".parse().unwrap())));
    }
}
