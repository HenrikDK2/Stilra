//! On-link IP prefixes, with host bits cleared.

use std::{
    fmt,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
};

/// An IPv4 or IPv6 prefix such as `192.168.1.0/24` or `fd00::/64`.
///
/// ```
/// let prefix = stilra_network_api::Prefix::new("192.168.1.20".parse().unwrap(), 24).unwrap();
/// assert_eq!(prefix.to_string(), "192.168.1.0/24");
/// assert!(prefix.contains("192.168.1.1".parse().unwrap()));
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Prefix {
    network: IpAddr,
    len: u8,
}

impl Prefix {
    /// None when `len` exceeds the address width.
    pub fn new(address: IpAddr, len: u8) -> Option<Self> {
        let network = match address {
            IpAddr::V4(address) if len <= 32 => IpAddr::V4(Ipv4Addr::from(
                u32::from(address) & mask(u128::from(len), 32) as u32,
            )),
            IpAddr::V6(address) if len <= 128 => {
                IpAddr::V6(Ipv6Addr::from(u128::from(address) & mask(len.into(), 128)))
            }
            _ => return None,
        };

        Some(Self { network, len })
    }

    pub fn network(&self) -> IpAddr {
        self.network
    }

    /// Number of leading network bits.
    pub fn bits(&self) -> u8 {
        self.len
    }

    /// True for a single address (`/32` or `/128`).
    pub fn is_host(&self) -> bool {
        self.len == if self.network.is_ipv4() { 32 } else { 128 }
    }

    pub fn contains(&self, address: IpAddr) -> bool {
        Self::new(address, self.len).is_some_and(|other| other.network == self.network)
    }
}

/// The top `len` bits of a `width`-bit address.
fn mask(len: u128, width: u32) -> u128 {
    let all = u128::MAX >> (128 - width);

    all.checked_shl((u128::from(width) - len) as u32)
        .map_or(0, |bits| bits & all)
}

impl fmt::Display for Prefix {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}/{}", self.network, self.len)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prefix(address: &str, len: u8) -> Prefix {
        Prefix::new(address.parse().unwrap(), len).unwrap()
    }

    #[test]
    fn host_bits_are_cleared_for_both_families() {
        assert_eq!(prefix("192.168.1.77", 24).to_string(), "192.168.1.0/24");
        assert_eq!(
            prefix("2001:db8:1:2:3:4:5:6", 64).to_string(),
            "2001:db8:1:2::/64"
        );
        assert_eq!(prefix("10.1.2.3", 0).to_string(), "0.0.0.0/0");
        assert_eq!(prefix("2001:db8::1", 0).to_string(), "::/0");
        assert_eq!(prefix("2001:db8::1", 128).to_string(), "2001:db8::1/128");
    }

    #[test]
    fn membership_and_limits() {
        let lan = prefix("192.168.1.0", 24);

        assert!(lan.contains("192.168.1.254".parse().unwrap()));
        assert!(!lan.contains("192.168.2.1".parse().unwrap()));
        assert!(!lan.contains("::1".parse().unwrap()));
        assert!(prefix("10.0.0.1", 32).is_host() && !lan.is_host());
        assert!(Prefix::new("10.0.0.1".parse().unwrap(), 33).is_none());
        assert!(Prefix::new("::1".parse().unwrap(), 129).is_none());
    }
}
