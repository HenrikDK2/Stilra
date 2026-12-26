//! What makes two moments on the same machine "the same network".

use std::fmt;
use std::fmt::Write as _;

/// An Ethernet hardware address.
///
/// ```
/// let mac = stilra_network_api::Mac::parse("AC:84:C6:DA:2B:20").unwrap();
/// assert_eq!(mac.to_string(), "ac:84:c6:da:2b:20");
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Mac(pub [u8; 6]);

impl Mac {
    /// Six colon-separated hex pairs. All-zero addresses are not hardware addresses.
    pub fn parse(text: &str) -> Option<Self> {
        let mut bytes = [0u8; 6];
        let mut parts = text.split(':');

        for byte in &mut bytes {
            let part = parts.next().filter(|part| part.len() == 2)?;
            *byte = u8::from_str_radix(part, 16).ok()?;
        }

        (parts.next().is_none() && bytes != [0; 6]).then_some(Self(bytes))
    }
}

impl fmt::Display for Mac {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let pairs: Vec<_> = self.0.iter().map(|byte| format!("{byte:02x}")).collect();

        formatter.write_str(&pairs.join(":"))
    }
}

/// A Wi-Fi network name. SSIDs are bytes, not necessarily UTF-8.
///
/// ```
/// let ssid = stilra_network_api::Ssid::new(b"Home".to_vec());
/// assert_eq!(ssid.to_string(), "Home");
/// ```
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Ssid(Vec<u8>);

impl Ssid {
    pub fn new(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

/// Lossy text for display; never use it to compare networks. Anyone in range picks the bytes, so
/// characters that break or reorder a line show as U+FFFD.
impl fmt::Display for Ssid {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = String::from_utf8_lossy(&self.0);

        formatter.write_str(&text.replace(stilra_announce::reorders, "\u{fffd}"))
    }
}

/// The identity of a physical network, complete enough to trust a previous decision about it.
///
/// A Wi-Fi network is its connection profile and SSID. An Ethernet network is its connection
/// profile and the gateway's hardware address, so plugging the same profile into a different
/// network yields a different identity.
///
/// ```
/// use stilra_network_api::{Identity, Mac};
/// let office = Identity::Ethernet {
///     uuid: "0f9c5a0e-5f07-4f1d-8b0e-2f6f3d9b1a11".into(),
///     gateway_mac: Mac::parse("ac:84:c6:da:2b:20").unwrap(),
/// };
/// assert_eq!(
///     office.key(),
///     "ethernet:0f9c5a0e-5f07-4f1d-8b0e-2f6f3d9b1a11:ac:84:c6:da:2b:20"
/// );
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Identity {
    Wifi { uuid: String, ssid: Ssid },
    Ethernet { uuid: String, gateway_mac: Mac },
}

impl Identity {
    /// A stable, injective text form for storage and map keys: `wifi:UUID:SSID-HEX` or
    /// `ethernet:UUID:MAC`. The format never changes between releases.
    pub fn key(&self) -> String {
        match self {
            Self::Wifi { uuid, ssid } => {
                let hex: String = ssid.as_bytes().iter().fold(String::new(), |mut out, b| {
                    let _ = write!(out, "{b:02x}");
                    out
                });

                format!("wifi:{}:{hex}", uuid.to_ascii_lowercase())
            }
            Self::Ethernet { uuid, gateway_mac } => {
                format!("ethernet:{}:{gateway_mac}", uuid.to_ascii_lowercase())
            }
        }
    }

    pub fn uuid(&self) -> &str {
        match self {
            Self::Wifi { uuid, .. } | Self::Ethernet { uuid, .. } => uuid,
        }
    }
}

#[test]
fn a_broadcast_name_cannot_break_or_reorder_the_line_it_shows_on() {
    let shown = |bytes: &[u8]| Ssid::new(bytes.to_vec()).to_string();

    assert_eq!(shown("Café 👩‍💻".as_bytes()), "Café 👩‍💻");
    assert_eq!(
        shown("Home\u{202e}eert\n".as_bytes()),
        "Home\u{fffd}eert\u{fffd}"
    );
    assert_eq!(shown(&[0xff, b'a']), "\u{fffd}a");
}
