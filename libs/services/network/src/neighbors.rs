//! Hardware addresses of neighbours, as the kernel resolved them.
//!
//! [`NeighborTable::read`] dumps the kernel's ARP and NDP tables over rtnetlink, which
//! needs no privilege, so IPv6-only gateways resolve too. The addresses feed network
//! identity and trust, so only entries the kernel confirmed recently count: reachable
//! or permanent. Stale, delay and probe entries may hold a spoofed or outdated address.
//! `/proc/net/arp` cannot tell the states apart, so it is only parsed by [`NeighborTable::from_arp`].

use crate::Mac;
use std::{io, net::IpAddr};
use stilra_sys::event::Timer;
use stilra_sys_net::netlink;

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
        Ok(Self::from_dump(&netlink::dump_neighbors()?, &interfaces()))
    }

    /// Trigger asynchronous kernel ARP/NDP re-verification for each unconfirmed
    /// `(interface, address)` pair without blocking the caller's event loop.
    pub fn nudge_missing(wanted: &[(String, IpAddr)]) {
        for (interface, ip) in wanted {
            nudge(interface, *ip);
        }
    }

    /// Read the table, nudging `wanted` `(interface, address)` neighbours that
    /// the kernel has not confirmed (an idle gateway goes stale) and re-reading
    /// until they are or about a second passed. Those still unconfirmed stay unresolved.
    pub fn read_confirming(wanted: &[(String, IpAddr)]) -> io::Result<Self> {
        settle(
            wanted,
            Self::read,
            |(interface, ip)| nudge(interface, *ip),
            |duration| Timer::sleep(duration).map_err(io::Error::other),
        )
    }

    /// Confirmed (reachable or permanent) entries of an rtnetlink neighbour dump, named by `(index, name)` pairs.
    pub fn from_dump(dump: &[u8], names: &[(u32, String)]) -> Self {
        Self(
            netlink::neighbors(dump)
                .into_iter()
                .filter(|entry| entry.state & RESOLVED != 0)
                .filter_map(|entry| {
                    // perf-ok: small bounded `names`; linear scan beats building an index
                    let (_, name) = names.iter().find(|(index, _)| *index == entry.index)?;
                    Some(Neighbor {
                        interface: name.clone(),
                        ip: entry.ip,
                        mac: Mac(entry.mac).filter_hardware()?,
                    })
                })
                .collect(),
        )
    }

    /// Parse `/proc/net/arp`. Unresolved entries and the header are skipped.
    pub fn from_arp(text: &str) -> Self {
        Self(text.lines().filter_map(arp_entry).collect())
    }

    /// The resolved hardware address of `ip` on `interface`.
    pub fn mac(&self, interface: &str, ip: IpAddr) -> Option<Mac> {
        self.0
            .iter()
            .find(|entry| entry.interface == interface && entry.ip == ip)
            .map(|entry| entry.mac)
    }
}

/// NUD states whose hardware address the kernel recently confirmed: reachable, permanent.
const RESOLVED: u16 = netlink::REACHABLE | PERMANENT;
const PERMANENT: u16 = 0x80;

/// How often and how many times a nudged neighbour is looked up again.
const POLLS: u32 = 10;
const POLL_EVERY: std::time::Duration = std::time::Duration::from_millis(100);

/// Read once; if some `wanted` entry is unconfirmed, `probe` each such entry
/// once and re-read every [`POLL_EVERY`] for up to [`POLLS`] times.
fn settle(
    wanted: &[(String, IpAddr)],
    mut read: impl FnMut() -> io::Result<NeighborTable>,
    mut probe: impl FnMut(&(String, IpAddr)),
    mut sleep: impl FnMut(std::time::Duration) -> io::Result<()>,
) -> io::Result<NeighborTable> {
    let mut table = read()?;
    let missing = |table: &NeighborTable| {
        wanted
            .iter()
            .filter(|(interface, ip)| table.mac(interface, *ip).is_none())
            .count()
    };
    if missing(&table) == 0 {
        return Ok(table);
    }
    for entry in wanted
        .iter()
        .filter(|(interface, ip)| table.mac(interface, *ip).is_none())
    {
        probe(entry);
    }
    for _ in 0..POLLS {
        sleep(POLL_EVERY)?;
        table = read()?;
        if missing(&table) == 0 {
            break;
        }
    }
    Ok(table)
}

/// One empty datagram to the discard port: the kernel re-verifies the
/// neighbour entry (delay, probe, reachable) to deliver it. Nothing is read back.
fn nudge(interface: &str, ip: IpAddr) {
    use std::net::{SocketAddr, SocketAddrV6, UdpSocket};
    let index = interfaces()
        .into_iter()
        .find_map(|(index, name)| (name == interface).then_some(index))
        .unwrap_or(0);
    let (bind, target) = match ip {
        IpAddr::V4(_) => ("0.0.0.0:0", SocketAddr::new(ip, 9)),
        IpAddr::V6(v6) => ("[::]:0", SocketAddr::V6(SocketAddrV6::new(v6, 9, 0, index))),
    };
    if let Ok(socket) = UdpSocket::bind(bind) {
        let _ = socket.send_to(&[], target);
    }
}

/// Interface indexes and names from sysfs.
fn interfaces() -> Vec<(u32, String)> {
    let Ok(entries) = std::fs::read_dir("/sys/class/net") else {
        return Vec::new();
    };
    entries
        .flatten()
        .take(1024)
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let text = std::fs::read_to_string(entry.path().join("ifindex")).ok()?;
            Some((text.trim().parse().ok()?, name))
        })
        .collect()
}

impl Mac {
    fn filter_hardware(self) -> Option<Self> {
        (self.0 != [0; 6]).then_some(self)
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

    fn neighbour_message(family: u8, index: u32, state: u16, ip: &[u8], mac: &[u8]) -> Vec<u8> {
        let attribute = |kind: u16, value: &[u8]| {
            let mut bytes = ((4 + value.len()) as u16).to_ne_bytes().to_vec();
            bytes.extend(kind.to_ne_bytes());
            bytes.extend(value);
            bytes.resize(bytes.len().next_multiple_of(4), 0);
            bytes
        };
        let mut body = vec![family, 0, 0, 0];
        body.extend(index.to_ne_bytes());
        body.extend(state.to_ne_bytes());
        body.extend([0, 0]);
        body.extend(attribute(1, ip));
        body.extend(attribute(2, mac));
        let mut message = ((16 + body.len()) as u32).to_ne_bytes().to_vec();
        message.extend(28u16.to_ne_bytes());
        message.extend([0; 10]);
        message.extend(body);
        message
    }

    #[test]
    fn dumps_resolve_ipv6_routers_by_interface_name() {
        let router: std::net::Ipv6Addr = "fe80::1".parse().unwrap();
        let mac = [0xac, 0x84, 0xc6, 0xda, 0x2b, 0x20];
        let mut dump = neighbour_message(10, 3, netlink::REACHABLE, &router.octets(), &mac);
        dump.extend(neighbour_message(2, 3, 0x01, &[192, 168, 0, 9], &mac));
        dump.extend(neighbour_message(
            2,
            9,
            netlink::REACHABLE,
            &[10, 0, 0, 1],
            &mac,
        ));
        let table = NeighborTable::from_dump(&dump, &[(3, "enp4s0".into())]);

        assert_eq!(
            table.mac("enp4s0", IpAddr::V6(router)),
            Mac::parse("ac:84:c6:da:2b:20")
        );
        assert_eq!(table.mac("enp4s0", "192.168.0.9".parse().unwrap()), None);
        assert_eq!(table.0.len(), 1);
    }

    #[test]
    fn unconfirmed_gateways_are_nudged_and_reread_until_confirmed() {
        let wanted = [("eth0".to_string(), "10.0.0.1".parse::<IpAddr>().unwrap())];
        let confirmed = NeighborTable::from_arp("h\n10.0.0.1 0x1 0x2 ac:84:c6:da:2b:20 * eth0\n");
        let (mut reads, mut probes, mut sleeps) = (0, 0, 0);
        let table = settle(
            &wanted,
            || {
                reads += 1;
                Ok(if reads >= 4 {
                    confirmed.clone()
                } else {
                    NeighborTable::default()
                })
            },
            |_| probes += 1,
            |_| {
                sleeps += 1;
                Ok(())
            },
        )
        .unwrap();
        assert_eq!((reads, probes, sleeps), (4, 1, 3));
        assert!(table.mac("eth0", wanted[0].1).is_some());

        // Never confirmed: bounded, and still no MAC.
        let (mut reads, mut probes) = (0, 0);
        let table = settle(
            &wanted,
            || {
                reads += 1;
                Ok(NeighborTable::default())
            },
            |_| probes += 1,
            |_| Ok(()),
        )
        .unwrap();
        assert_eq!((reads, probes), (1 + POLLS, 1));
        assert!(table.mac("eth0", wanted[0].1).is_none());

        // Already confirmed: no probe, no wait.
        let mut nudged = false;
        settle(
            &wanted,
            || Ok(confirmed.clone()),
            |_| nudged = true,
            |_| panic!(),
        )
        .unwrap();
        assert!(!nudged);
    }

    #[test]
    fn unconfirmed_entries_are_not_resolved() {
        let mac = [0xac, 0x84, 0xc6, 0xda, 0x2b, 0x20];
        let mut dump = Vec::new();
        for (n, state) in [netlink::STALE, netlink::DELAY, netlink::PROBE, PERMANENT]
            .into_iter()
            .enumerate()
        {
            dump.extend(neighbour_message(
                2,
                3,
                state,
                &[10, 0, 0, n as u8 + 1],
                &mac,
            ));
        }
        let table = NeighborTable::from_dump(&dump, &[(3, "enp4s0".into())]);
        let ask = |last: u8| table.mac("enp4s0", IpAddr::from([10, 0, 0, last]));
        assert_eq!((ask(1), ask(2), ask(3)), (None, None, None));
        assert_eq!(ask(4), Mac::parse("ac:84:c6:da:2b:20"));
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
