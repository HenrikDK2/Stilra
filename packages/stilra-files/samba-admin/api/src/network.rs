//! Network identities and per-share availability. These are data only: the
//! guard compares them with what NetworkManager and ZeroTier report and never
//! trusts a name or an address alone. Local keys match
//! `stilra_network_api::Identity::key`.
use std::fmt;

/// One network a share can be limited to or the owner can mark private.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Network {
    /// NetworkManager connection UUID and the SSID bytes in lowercase hex.
    Wifi { uuid: String, ssid: String },
    /// NetworkManager connection UUID and the default gateway's MAC address.
    Ethernet { uuid: String, gateway: [u8; 6] },
    /// ZeroTier network ID.
    ZeroTier(u64),
}

/// Where a share answers. Enforced by the firewall for the union of all
/// shares and again per share when a person opens it.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum Availability {
    /// Private ZeroTier networks and local networks the owner marked private.
    #[default]
    Private,
    Only(Network),
    All,
}

fn uuid(text: &str) -> bool {
    text.len() == 36
        && text.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_digit() || (b'a'..=b'f').contains(&b)
            }
        })
}

fn hex(text: &str) -> bool {
    text.bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub fn parse_mac(text: &str) -> Option<[u8; 6]> {
    let mut bytes = [0; 6];
    let mut parts = text.split(':');
    for byte in &mut bytes {
        let part = parts.next()?;
        if part.len() != 2 || !part.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        *byte = u8::from_str_radix(part, 16).ok()?;
    }
    parts.next().is_none().then_some(bytes)
}

pub fn format_mac(mac: &[u8; 6]) -> String {
    use fmt::Write;
    let mut text = String::with_capacity(17);
    for (index, b) in mac.iter().enumerate() {
        if index > 0 {
            text.push(':');
        }
        _ = write!(text, "{b:02x}");
    }
    text
}

impl Network {
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.splitn(3, ':');
        let kind = parts.next()?;
        let first = parts.next()?;
        let second = parts.next();
        let network = match (kind, second) {
            ("wifi", Some(ssid))
                if uuid(first) && ssid.len() % 2 == 0 && (2..=64).contains(&ssid.len()) =>
            {
                hex(ssid).then(|| Self::Wifi {
                    uuid: first.into(),
                    ssid: ssid.into(),
                })?
            }
            ("ethernet", Some(mac)) if uuid(first) => Self::Ethernet {
                uuid: first.into(),
                gateway: parse_mac(mac).filter(|m| m[0] & 1 == 0 && *m != [0; 6])?,
            },
            ("zerotier", None) if first.len() == 16 && hex(first) => {
                Self::ZeroTier(u64::from_str_radix(first, 16).ok()?)
            }
            _ => return None,
        };
        (network.to_string() == text).then_some(network)
    }

    /// Only local networks can be marked private. ZeroTier networks are
    /// private when the controller says so.
    pub fn local(&self) -> bool {
        !matches!(self, Self::ZeroTier(_))
    }
}

impl fmt::Display for Network {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Wifi { uuid, ssid } => write!(formatter, "wifi:{uuid}:{ssid}"),
            Self::Ethernet { uuid, gateway } => {
                write!(formatter, "ethernet:{uuid}:{}", format_mac(gateway))
            }
            Self::ZeroTier(id) => write!(formatter, "zerotier:{id:016x}"),
        }
    }
}

impl Availability {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "private" => Some(Self::Private),
            "all" => Some(Self::All),
            _ => Network::parse(text.strip_prefix("only ")?).map(Self::Only),
        }
    }
}

impl fmt::Display for Availability {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Private => formatter.write_str("private"),
            Self::All => formatter.write_str("all"),
            Self::Only(network) => write!(formatter, "only {network}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const UUID: &str = "0b8e4a3c-5a4f-4d1e-9a51-6f1e2d3c4b5a";

    #[test]
    fn identities_round_trip_and_reject_noncanonical_text() {
        for text in [
            format!("wifi:{UUID}:486f6d65"),
            format!("ethernet:{UUID}:02:11:22:33:44:55"),
            "zerotier:8056c2e21c000001".into(),
        ] {
            let network = Network::parse(&text).unwrap();
            assert_eq!(network.to_string(), text);
            let only = format!("only {text}");
            assert_eq!(Availability::parse(&only).unwrap().to_string(), only);
        }
        for bad in [
            format!("wifi:{UUID}:486F6D65"),
            format!("wifi:{UUID}:"),
            format!("wifi:{UUID}:486"),
            format!("wifi:{}:486f", UUID.to_uppercase()),
            format!("ethernet:{UUID}:01:11:22:33:44:55"),
            format!("ethernet:{UUID}:02:11:22:33:44:55:66"),
            format!("ethernet:{UUID}:02:11:22:33:44:5"),
            "zerotier:8056C2E21C000001".into(),
            "zerotier:8056c2e21c00001".into(),
            "wifi".into(),
        ] {
            assert_eq!(Network::parse(&bad), None, "{bad}");
        }
        assert_eq!(Availability::parse("private"), Some(Availability::Private));
        assert_eq!(Availability::parse("all"), Some(Availability::All));
        assert_eq!(Availability::parse("only"), None);
        assert_eq!(Availability::parse("All"), None);
    }

    #[test]
    fn macs_accept_either_hex_case_and_format_lowercase() {
        let mac = [0x02, 0xab, 0xcd, 0xef, 0x00, 0x9f];
        assert_eq!(parse_mac("02:AB:cd:Ef:00:9F"), Some(mac));
        assert_eq!(format_mac(&mac), "02:ab:cd:ef:00:9f");
        for bad in [
            "+2:ab:cd:ef:00:9f",
            "g2:ab:cd:ef:00:9f",
            "02:ab:cd:ef:00:9",
            "é:ab:cd:ef:00:9f",
        ] {
            assert_eq!(parse_mac(bad), None, "{bad}");
        }
    }
}
