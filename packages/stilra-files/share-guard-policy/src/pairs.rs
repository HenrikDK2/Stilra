//! Which (interface, on-link prefix) pairs may reach each share. The firewall
//! admits the union; the connection check narrows it to one share. Anything
//! the guard cannot identify contributes nothing.
use std::{
    collections::{BTreeMap, BTreeSet},
    net::IpAddr,
};
use stilra_samba_admin_api::{Availability, Network};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Prefix {
    /// Network address with host bits cleared.
    pub address: IpAddr,
    pub length: u8,
}

impl Prefix {
    /// Only prefixes narrow enough to be one link. Link-local, loopback and
    /// default-route sized prefixes never qualify.
    #[inline]
    pub fn new(address: IpAddr, length: u8) -> Option<Self> {
        let (bits, minimum, maximum) = match address {
            IpAddr::V4(v4) if !v4.is_loopback() && !v4.is_link_local() => {
                (u128::from(u32::from(v4)) << 96, 8, 32)
            }
            IpAddr::V6(v6) if !v6.is_loopback() && !v6.is_unicast_link_local() => {
                (u128::from(v6), 48, 128)
            }
            _ => return None,
        };
        if !(minimum..=maximum).contains(&length) || address.is_multicast() {
            return None;
        }
        let total = if address.is_ipv4() { 32 } else { 128 };
        let keep = u128::MAX << (128 - u32::from(length));
        let cleared = bits & keep;
        let address = match address {
            IpAddr::V4(_) => IpAddr::V4(((cleared >> 96) as u32).into()),
            IpAddr::V6(_) => IpAddr::V6(cleared.into()),
        };
        debug_assert!(length <= total);
        Some(Self { address, length })
    }

    /// Every address of `other` lies in `self`.
    #[inline]
    pub fn covers(&self, other: &Self) -> bool {
        self.length <= other.length && self.contains(other.address)
    }

    #[inline]
    pub fn contains(&self, ip: IpAddr) -> bool {
        Self::new(ip, self.length).is_some_and(|p| p.address == self.address)
            && ip.is_ipv4() == self.address.is_ipv4()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Link {
    pub interface: String,
    /// `None` when NetworkManager could not identify it.
    pub network: Option<Network>,
    /// A ZeroTier network the controller reports as `PRIVATE`.
    pub zerotier_private: bool,
    pub prefixes: Vec<Prefix>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Observed {
    /// NetworkManager or ZeroTier did not answer: expose nothing.
    Unknown,
    Known(Vec<Link>),
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Pair {
    pub interface: String,
    pub prefix: Prefix,
}

pub struct Share<'a> {
    pub name: &'a str,
    pub owner: u32,
    pub available: &'a Availability,
}

fn private(link: &Link, trusted: &[Network]) -> bool {
    match &link.network {
        Some(Network::ZeroTier(_)) => link.zerotier_private,
        Some(network) => trusted.contains(network),
        None => false,
    }
}

fn reaches(share: &Share<'_>, link: &Link, trust: &BTreeMap<u32, Vec<Network>>) -> bool {
    match share.available {
        Availability::Private => private(link, trust.get(&share.owner).map_or(&[], Vec::as_slice)),
        Availability::Only(network) => link.network.as_ref() == Some(network),
        Availability::All => true,
    }
}

/// Whether `name` is a safe Linux interface name (1..16 bytes, ASCII alnum/`-`/`_`/`.`).
#[inline]
pub fn valid_interface(name: &str) -> bool {
    (1..16).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// Allowed pairs per share name (lowercase, as Samba reports `%S`).
pub fn allowed(
    shares: &[Share<'_>],
    trust: &BTreeMap<u32, Vec<Network>>,
    observed: &Observed,
) -> BTreeMap<String, BTreeSet<Pair>> {
    let mut result = BTreeMap::new();
    let Observed::Known(links) = observed else {
        return result;
    };
    for share in shares {
        let pairs: BTreeSet<_> = links
            .iter()
            .filter(|link| valid_interface(&link.interface) && reaches(share, link, trust))
            .flat_map(|link| {
                link.prefixes.iter().map(|prefix| Pair {
                    interface: link.interface.clone(),
                    prefix: *prefix,
                })
            })
            .collect();
        result.insert(share.name.to_lowercase(), pairs);
    }
    result
}

pub fn union(allowed: &BTreeMap<String, BTreeSet<Pair>>) -> BTreeSet<Pair> {
    allowed.values().flatten().cloned().collect()
}

#[cfg(test)]
mod tests;
