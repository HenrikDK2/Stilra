//! Devices that sign in: pinned per person and banned per source. Keys are
//! the most stable identity the host can verify. A ZeroTier node ID is bound
//! to the peer's key, so a new virtual IP cannot escape a ban. A LAN device
//! is its hardware address; its IP is shown but never trusted alone.
use std::{
    collections::BTreeMap,
    fmt,
    fs::{File, OpenOptions},
    io,
    net::IpAddr,
    os::unix::fs::OpenOptionsExt,
    path::Path,
};
use stilra_json::{Dict, Style, Value, dumps, parse};

use super::network::{format_mac, parse_mac};

/// In its own directory: the only state Samba's connection check writes.
pub const PINS: &str = "/var/lib/stilra-samba/pins/pins.json";
/// Refused new devices per person, waiting for Allow or Block. Same format
/// as [`PINS`]; written by the connection check under the pin lock.
pub const WAITING: &str = "/var/lib/stilra-samba/pins/waiting.json";
/// Waits for the lock every change of [`PINS`] and [`WAITING`] holds; it ends with the file.
pub fn lock() -> io::Result<File> {
    let lock = OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(Path::new(PINS).with_file_name("lock"))?;
    lock.lock()?;

    Ok(lock)
}

pub const BANS: &str = "/var/lib/stilra-samba/bans.json";
pub const MAX_DEVICES: usize = 4096;

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Device {
    /// 40-bit ZeroTier node ID.
    ZeroTier(u64),
    Mac([u8; 6]),
    /// A source without a hardware address. Bans only; never pinned.
    Ip(IpAddr),
}

impl Device {
    pub fn parse(text: &str) -> Option<Self> {
        let (kind, value) = text.split_once(':')?;
        let device = match kind {
            "zt" if value.len() == 10 => Self::ZeroTier(u64::from_str_radix(value, 16).ok()?),
            "mac" => Self::Mac(parse_mac(value).filter(|m| m[0] & 1 == 0 && *m != [0; 6])?),
            "ip" => Self::Ip(value.parse().ok()?),
            _ => return None,
        };
        (device.to_string() == text).then_some(device)
    }

    pub fn pinnable(self) -> bool {
        !matches!(self, Self::Ip(_))
    }
}

impl fmt::Display for Device {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroTier(node) => write!(formatter, "zt:{node:010x}"),
            Self::Mac(mac) => write!(formatter, "mac:{}", format_mac(mac)),
            Self::Ip(ip) => write!(formatter, "ip:{ip}"),
        }
    }
}

pub type Pins = BTreeMap<String, Vec<Device>>;

/// Whether `device` waits for Allow or Block on `account`. Only such a
/// device can be allowed: a pin is never created for one nobody saw.
pub fn waits(waiting: &Pins, account: &str, device: Device) -> bool {
    waiting
        .get(account)
        .is_some_and(|list| list.contains(&device))
}

/// Unix seconds, the time base of ban and strike records.
pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

pub fn encode_pins(pins: &Pins) -> Option<String> {
    Some(dumps(&pins_value(pins)?, Style::Indent) + "\n")
}

pub fn pins_value(pins: &Pins) -> Option<Value> {
    let mut root = Dict::new();
    let mut total = 0;
    for (account, devices) in pins {
        total += devices.len();
        let unique: std::collections::BTreeSet<_> = devices.iter().collect();
        if !crate::people::generated_account(account)
            || devices.is_empty()
            || unique.len() != devices.len()
            || !devices.iter().all(|d| d.pinnable())
        {
            return None;
        }
        let list = devices.iter().map(|d| Value::Str(d.to_string())).collect();
        root.insert(account.as_str(), Value::List(list));
    }
    (total <= MAX_DEVICES).then_some(Value::Dict(root))
}

pub fn decode_pins(bytes: &[u8]) -> Option<Pins> {
    if bytes.is_empty() {
        return Some(Pins::new());
    }
    pins_from(&parse(bytes).ok()?)
}

pub fn pins_from(value: &Value) -> Option<Pins> {
    let Value::Dict(root) = value else {
        return None;
    };
    let mut pins = Pins::new();
    for (account, list) in root.iter() {
        let Value::List(items) = list else {
            return None;
        };
        let devices = items
            .iter()
            .map(|v| Device::parse(v.as_str()?))
            .collect::<Option<Vec<_>>>()?;
        pins.insert(account.as_str().into(), devices);
    }
    pins_value(&pins)?;
    Some(pins)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Reason {
    /// An account it tried was locked out twice within a day.
    Lockout,
    /// Too many failed sign-ins from this source, twice within a day.
    Source,
    /// The owner chose Block.
    Owner,
}

impl Reason {
    fn text(self) -> &'static str {
        match self {
            Self::Lockout => "lockout",
            Self::Source => "source",
            Self::Owner => "owner",
        }
    }
}

/// A permanent ban, or a record of a temporary block or lockout that counts
/// as a strike toward one.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Entry {
    /// `zt:…`, `mac:…`, `ip:…` or, for strikes only, `account:NAME`.
    pub key: String,
    pub reason: Reason,
    /// Unix seconds.
    pub at: u64,
    /// The owner whose Block or whose person's lockout caused it. `None`
    /// for attacks on no particular owner; every owner sees those.
    pub owner: Option<u32>,
}

impl Entry {
    pub fn visible_to(&self, uid: u32) -> bool {
        self.owner.is_none_or(|owner| owner == uid)
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Bans {
    pub banned: Vec<Entry>,
    pub strikes: Vec<Entry>,
}

fn key(text: &str) -> bool {
    Device::parse(text).is_some()
        || text
            .strip_prefix("account:")
            .is_some_and(crate::people::generated_account)
}

pub(crate) fn rows(list: &[Entry]) -> Value {
    Value::List(
        list.iter()
            .map(|e| {
                let mut row = Dict::new();
                row.insert("key", Value::Str(e.key.clone()));
                row.insert("reason", Value::Str(e.reason.text().into()));
                row.insert("at", Value::Int(e.at as i64));
                if let Some(owner) = e.owner {
                    row.insert("owner", Value::Int(owner.into()));
                }
                Value::Dict(row)
            })
            .collect(),
    )
}

pub(crate) fn entries(value: &Value) -> Option<Vec<Entry>> {
    let Value::List(items) = value else {
        return None;
    };
    items
        .iter()
        .map(|row| {
            let reason = [Reason::Lockout, Reason::Source, Reason::Owner]
                .into_iter()
                .find(|r| Some(r.text()) == row.get("reason").as_str())?;
            Some(Entry {
                key: row.get("key").as_str().filter(|k| key(k))?.into(),
                reason,
                at: u64::try_from(row.get("at").as_i64()?).ok()?,
                owner: match row.get("owner") {
                    Value::Null => None,
                    owner => Some(u32::try_from(owner.as_i64()?).ok()?),
                },
            })
        })
        .collect()
}

impl Bans {
    pub fn is_banned(&self, device: &Device) -> bool {
        let text = device.to_string();
        self.banned.iter().any(|e| e.key == text)
    }

    pub fn encode(&self) -> Option<String> {
        let banned_devices = self.banned.iter().all(|e| Device::parse(&e.key).is_some());
        if !banned_devices || self.banned.len() + self.strikes.len() > MAX_DEVICES {
            return None;
        }
        let mut root = Dict::new();
        root.insert("banned", rows(&self.banned));
        root.insert("strikes", rows(&self.strikes));
        Some(dumps(&Value::Dict(root), Style::Indent) + "\n")
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.is_empty() {
            return Some(Self::default());
        }
        let root = parse(bytes).ok()?;
        let bans = Self {
            banned: entries(root.get("banned"))?,
            strikes: entries(root.get("strikes"))?,
        };
        bans.encode()?;
        Some(bans)
    }
}

#[cfg(test)]
mod tests;
