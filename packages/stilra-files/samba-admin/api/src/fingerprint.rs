//! What a trusted local network looked like when its owner trusted it, and
//! the router key that proves it is the same network. Recorded by the share
//! guard the first time it sees the network after "Trust this network".
use std::{fmt, net::IpAddr};
use stilra_json::{Dict, Value};

use super::network::{format_mac, parse_mac};

const MAX_ROUTERS: usize = 2;
const MAX_PREFIXES: usize = 16;
/// Room for an RSA-8192 key; real router keys are far smaller.
const MAX_KEY: usize = 2048;

/// A default router and its hardware address, when the kernel resolved it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Router {
    pub ip: IpAddr,
    pub mac: Option<[u8; 6]>,
}

/// Signals any device on the network can see. Each one alone is easy to
/// copy; together they rule out a different network that merely shares a
/// router address or a profile.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Fingerprint {
    /// The identifying router first (IPv4 when configured), then the other family's.
    pub routers: Vec<Router>,
    /// DHCPv4 server identifier.
    pub dhcp: Option<IpAddr>,
    /// IPv4 subnets and IPv6 unique local prefixes. Provider IPv6 prefixes
    /// change on their own and are left out.
    pub prefixes: Vec<(IpAddr, u8)>,
    /// LLDP `chassis/port` of the switch port, when the link reports it.
    pub lldp: Option<String>,
}

/// How a current fingerprint compares with the recorded one.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Compared {
    Same,
    /// A recorded signal is not known yet, such as a router address the
    /// kernel has not resolved. Shares stay closed without a notice.
    Absent,
    Different,
}

/// The router's public key, pinned at trust time.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Anchor {
    /// The router offered no key: the network can only be recognized.
    None,
    /// DER `SubjectPublicKeyInfo` of the router's HTTPS certificate.
    Tls(Vec<u8>),
    /// SSH host key type and its `SHA256:` fingerprint.
    Ssh { kind: String, digest: String },
}

/// Seen from the owner: whether the router proves who it is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Strength {
    Verified,
    Recognized,
}

fn is_ula(ip: IpAddr) -> bool {
    matches!(ip, IpAddr::V6(v6) if v6.segments()[0] & 0xfe00 == 0xfc00)
}

/// Prefixes worth recording: IPv4 subnets and IPv6 unique local ones.
pub fn stable(address: IpAddr) -> bool {
    address.is_ipv4() || is_ula(address)
}

impl Fingerprint {
    /// Every recorded signal must agree. Signals of the identifying family
    /// must be present once the connection settled; the other family and
    /// LLDP count only while the link reports them.
    pub fn compare(&self, seen: &Self, settled: bool) -> Compared {
        let missing = if settled {
            Compared::Different
        } else {
            Compared::Absent
        };
        let primary = self.routers.first().map(|r| r.ip.is_ipv4());
        let mut worst = Compared::Same;
        for (index, router) in self.routers.iter().enumerate() {
            let family = |r: &&Router| r.ip.is_ipv4() == router.ip.is_ipv4();
            let found = match seen.routers.iter().find(family) {
                None if index == 0 => missing,
                None => Compared::Same,
                Some(now) if now.ip != router.ip => Compared::Different,
                Some(now) => match (router.mac, now.mac) {
                    (Some(was), Some(is)) if was != is => Compared::Different,
                    (Some(_), None) if index == 0 => Compared::Absent,
                    _ => Compared::Same,
                },
            };
            worst = worst.max(found);
        }
        worst = worst.max(match (self.dhcp, seen.dhcp) {
            (Some(was), Some(is)) if was != is => Compared::Different,
            (Some(_), None) => missing,
            _ => Compared::Same,
        });
        for ipv4 in [true, false] {
            let (was, is) = (family(&self.prefixes, ipv4), family(&seen.prefixes, ipv4));
            worst = worst.max(match () {
                _ if was.is_empty() || was == is => Compared::Same,
                _ if is.is_empty() && primary == Some(ipv4) => missing,
                _ if is.is_empty() => Compared::Same,
                _ => Compared::Different,
            });
        }
        if let (Some(was), Some(is)) = (&self.lldp, &seen.lldp)
            && was != is
        {
            worst = Compared::Different;
        }
        worst
    }

    pub fn to_value(&self) -> Value {
        let mut dict = Dict::new();
        let routers = self.routers.iter().map(|r| match r.mac {
            Some(mac) => format!("{} {}", r.ip, format_mac(&mac)),
            None => r.ip.to_string(),
        });
        dict.insert("routers", strings(routers));
        if let Some(dhcp) = self.dhcp {
            dict.insert("dhcp", Value::Str(dhcp.to_string()));
        }
        let prefixes = self
            .prefixes
            .iter()
            .map(|(ip, bits)| format!("{ip}/{bits}"));
        dict.insert("prefixes", strings(prefixes));
        if let Some(lldp) = &self.lldp {
            dict.insert("lldp", Value::Str(lldp.clone()));
        }
        Value::Dict(dict)
    }

    pub fn from_value(value: &Value) -> Option<Self> {
        let Value::Dict(dict) = value else {
            return None;
        };
        let known = ["routers", "dhcp", "prefixes", "lldp"];
        (dict.len() == known.iter().filter(|k| dict.contains_key(k)).count()).then_some(())?;
        let list = |key| value.get(key).items().iter().map(|v| v.as_str());
        let routers = list("routers")
            .map(|text| {
                let (ip, mac) = text?.split_once(' ').unwrap_or((text?, ""));
                Some(Router {
                    ip: ip.parse().ok()?,
                    mac: if mac.is_empty() {
                        None
                    } else {
                        Some(parse_mac(mac)?)
                    },
                })
            })
            .collect::<Option<Vec<_>>>()?;
        let prefixes = list("prefixes")
            .map(|text| {
                let (ip, bits) = text?.split_once('/')?;
                Some((ip.parse().ok()?, bits.parse().ok()?))
            })
            .collect::<Option<Vec<_>>>()?;
        let optional = |key| match value.get(key) {
            Value::Null => Some(None),
            other => Some(Some(other.as_str()?)),
        };
        let fingerprint = Self {
            routers,
            dhcp: optional("dhcp")?.map(str::parse).transpose().ok()?,
            prefixes,
            lldp: optional("lldp")?.map(str::to_owned),
        };
        fingerprint.valid().then_some(fingerprint)
    }

    fn valid(&self) -> bool {
        (1..=MAX_ROUTERS).contains(&self.routers.len())
            && self.prefixes.len() <= MAX_PREFIXES
            && self
                .prefixes
                .iter()
                .all(|(ip, bits)| *bits <= if ip.is_ipv4() { 32 } else { 128 })
            && self
                .lldp
                .as_ref()
                .is_none_or(|l| l.len() <= 512 && l.bytes().all(|b| b.is_ascii_graphic()))
    }
}

fn family(list: &[(IpAddr, u8)], ipv4: bool) -> Vec<(IpAddr, u8)> {
    let mut list: Vec<_> = list
        .iter()
        .filter(|(ip, _)| ip.is_ipv4() == ipv4)
        .copied()
        .collect();
    list.sort();
    list
}

fn strings(items: impl Iterator<Item = String>) -> Value {
    Value::List(items.map(Value::Str).collect())
}

fn ssh_text(text: &str, limit: usize) -> bool {
    (1..=limit).contains(&text.len())
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"+/=-.@_".contains(&b))
}

impl Anchor {
    pub fn strength(&self) -> Strength {
        match self {
            Self::None => Strength::Recognized,
            Self::Tls(_) | Self::Ssh { .. } => Strength::Verified,
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        let anchor = match text.split_once(':') {
            None if text == "none" => Self::None,
            Some(("tls", key)) => Self::Tls(
                stilra_os_api::base64::decode(key).filter(|k| (1..=MAX_KEY).contains(&k.len()))?,
            ),
            Some(("ssh", rest)) => {
                let (kind, digest) = rest.split_once(':')?;
                let hash = digest.strip_prefix("SHA256:")?;
                (ssh_text(kind, 64) && ssh_text(hash, 64)).then(|| Self::Ssh {
                    kind: kind.into(),
                    digest: digest.into(),
                })?
            }
            _ => return None,
        };
        (anchor.to_string() == text).then_some(anchor)
    }
}

impl fmt::Display for Anchor {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => formatter.write_str("none"),
            Self::Tls(key) => write!(formatter, "tls:{}", stilra_os_api::base64::encode(key)),
            Self::Ssh { kind, digest } => write!(formatter, "ssh:{kind}:{digest}"),
        }
    }
}

#[cfg(test)]
mod tests;
