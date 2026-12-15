//! What this computer learned about devices that tried a share: the name a
//! LAN device announces and when it was last seen. Root-only, beside the
//! pins and under their lock; owners read their devices in their view.
use std::collections::BTreeMap;
use stilra_json::{Dict, Style, Value, dumps, parse};

use super::devices::{Device, MAX_DEVICES};

pub const KNOWN: &str = "/var/lib/stilra-samba/pins/known.json";
/// Last-seen times move in steps of this many seconds, so a busy device
/// does not rewrite state on every connection.
pub const SEEN_STEP: u64 = 60;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Known {
    /// Announced over NetBIOS, Bonjour, LLMNR or reverse DNS; a hint only.
    pub name: Option<String>,
    /// Unix seconds of the last connection attempt.
    pub seen: u64,
}

pub type KnownDevices = BTreeMap<Device, Known>;

/// The text Files shows for a device: its announced name, else its address.
pub fn label(device: Device, known: Option<&Known>) -> String {
    if let Some(name) = known.and_then(|k| k.name.as_deref()) {
        return name.into();
    }
    match device {
        Device::ZeroTier(node) => format!("{node:010x}"),
        Device::Mac(mac) => super::network::format_mac(&mac),
        Device::Ip(ip) => ip.to_string(),
    }
}

/// Record a sighting. `true` when the stored state changed.
pub fn saw(devices: &mut KnownDevices, device: Device, now: u64) -> bool {
    let entry = devices.entry(device).or_default();
    if now < entry.seen.saturating_add(SEEN_STEP) && entry.seen != 0 {
        return false;
    }
    entry.seen = now;
    // The oldest sightings make room.
    while devices.len() > MAX_DEVICES {
        let Some(oldest) = devices.iter().min_by_key(|(_, k)| k.seen).map(|(d, _)| *d) else {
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
            Some((Device::parse(key.as_str())?, Known { name, seen }))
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
        assert!(saw(&mut devices, mac, 1000));
        assert!(!saw(&mut devices, mac, 1000 + SEEN_STEP - 1));
        assert!(saw(&mut devices, mac, 1000 + SEEN_STEP));
        devices.get_mut(&mac).unwrap().name = Some("ANNS-PC".into());
        saw(&mut devices, node, 5);
        let text = encode(&devices).unwrap();
        assert_eq!(decode(text.as_bytes()), Some(devices.clone()));
        assert_eq!(label(mac, devices.get(&mac)), "ANNS-PC");
        assert_eq!(label(node, devices.get(&node)), "89e92ceee5");
        assert_eq!(label(mac, None), "02:00:00:00:00:01");
        assert!(decode(text.replace("ANNS-PC", "A\u{202e}B").as_bytes()).is_none());
        assert_eq!(decode(b""), Some(KnownDevices::new()));
    }
}
