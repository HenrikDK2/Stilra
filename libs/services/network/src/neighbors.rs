//! Hardware addresses of neighbours, as the kernel resolved them.
//!
//! Only the IPv4 table is read for now, from `/proc/net/arp`: it needs no privilege, no
//! `unsafe` and no extra dependency. The IPv6 neighbour cache has no procfs view, so
//! IPv6-only gateways resolve to no address. [`NeighborTable::read`] is the one place to
//! switch to the rtnetlink neighbour dump of `stilra_sys::netlink` once that is on `dev`.

use crate::Mac;
use std::{io, net::IpAddr};

/// `ATF_COM`: the kernel completed address resolution for this entry.
const COMPLETE: u32 = 0x2;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Neighbor {
    pub interface: String,
    pub ip: IpAddr,
    pub mac: Mac,
}

/// Resolved neighbours of every interface.
///
/// ```
/// use stilra_network::{Mac, NeighborTable};
/// let table = NeighborTable::from_arp(
///     "IP address HW type Flags HW address Mask Device\n\
///      192.168.0.1 0x1 0x2 ac:84:c6:da:2b:20 * enp4s0\n",
/// );
/// let mac = table.mac("enp4s0", "192.168.0.1".parse().unwrap());
/// assert_eq!(mac, Mac::parse("ac:84:c6:da:2b:20"));
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NeighborTable(Vec<Neighbor>);

impl NeighborTable {
    /// Read the kernel's current table. An error means the table is unknown, not empty.
    pub fn read() -> io::Result<Self> {
        Ok(Self::from_arp(&std::fs::read_to_string("/proc/net/arp")?))
    }

    /// Parse `/proc/net/arp`. Unresolved entries and the header are skipped.
    pub fn from_arp(text: &str) -> Self {
        Self(text.lines().filter_map(arp_entry).collect())
    }

    pub fn from_entries(entries: impl IntoIterator<Item = Neighbor>) -> Self {
        Self(entries.into_iter().collect())
    }

    /// The resolved hardware address of `ip` on `interface`.
    pub fn mac(&self, interface: &str, ip: IpAddr) -> Option<Mac> {
        self.0
            .iter()
            .find(|entry| entry.interface == interface && entry.ip == ip)
            .map(|entry| entry.mac)
    }
}

fn arp_entry(line: &str) -> Option<Neighbor> {
    let mut fields = line.split_whitespace();
    let ip = fields.next()?.parse().ok()?;
    let flags = fields.nth(1)?;
    let flags = u32::from_str_radix(flags.trim_start_matches("0x"), 16).ok()?;
    let mac = Mac::parse(fields.next()?)?;
    let interface = fields.nth(1)?;

    (flags & COMPLETE != 0).then(|| Neighbor {
        interface: interface.into(),
        ip,
        mac,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TABLE: &str = "IP address       HW type     Flags       HW address            Mask     Device\n\
        192.168.0.110    0x1         0x2         08:27:a8:6e:99:6a     *        enp4s0\n\
        192.168.0.1      0x1         0x2         ac:84:c6:da:2b:20     *        enp4s0\n\
        192.168.0.77     0x1         0x0         00:00:00:00:00:00     *        enp4s0\n\
        10.160.107.45    0x1         0x2         12:93:c1:36:cf:c6     *        ztktiugy52\n";

    #[test]
    fn resolves_by_interface_and_address() {
        let table = NeighborTable::from_arp(TABLE);

        assert_eq!(
            table.mac("enp4s0", "192.168.0.1".parse().unwrap()),
            Mac::parse("ac:84:c6:da:2b:20")
        );
        assert_eq!(table.mac("wlan0", "192.168.0.1".parse().unwrap()), None);
        assert_eq!(table.mac("enp4s0", "10.160.107.45".parse().unwrap()), None);
    }

    #[test]
    fn unresolved_entries_and_garbage_are_skipped() {
        let table = NeighborTable::from_arp(TABLE);

        assert_eq!(table.mac("enp4s0", "192.168.0.77".parse().unwrap()), None);
        assert_eq!(
            NeighborTable::from_arp("nonsense\n\n1.2.3.4 0x1"),
            NeighborTable::default()
        );
    }
}
