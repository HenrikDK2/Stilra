//! Ask one device for the name it announces: DNS-SD instance names, NetBIOS
//! node status, and mDNS and LLMNR reverse lookups, all sent straight to it.
//!
//! Everything is a unicast UDP question to one address. Nothing
//! multicasts, and no resolver is asked: even a loopback one such as
//! systemd-resolved or dnsmasq may forward a private address's reverse lookup
//! off this machine. Answers are unauthenticated, so callers treat them as
//! display hints.
mod dns;
mod nbns;
#[cfg(test)]
mod tests;
mod text;

pub use text::{MAX_CHARS, Via, clean, invisible, reorders};

use std::{
    collections::hash_map::RandomState,
    hash::{BuildHasher, Hasher},
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket},
    thread,
    time::Duration,
};
use stilra_sys_runtime::time::monotonic_ns;

const SERVICES: [&str; 2] = ["_device-info._tcp.local", "_smb._tcp.local"];
/// Every way a name is asked for, best first. Each asks only the device.
const METHODS: [Via; 4] = [Via::Service, Via::NetBios, Via::Mdns, Via::Llmnr];

#[derive(Clone, Copy)]
pub struct Ports {
    pub netbios: u16,
    pub mdns: u16,
    pub llmnr: u16,
}

impl Default for Ports {
    fn default() -> Self {
        Self {
            netbios: 137,
            mdns: 5353,
            llmnr: 5355,
        }
    }
}

pub struct Lookup {
    pub ports: Ports,
    pub timeout: Duration,
}

impl Lookup {
    pub fn system() -> Self {
        Self {
            ports: Ports::default(),
            timeout: Duration::from_millis(700),
        }
    }

    /// The best name any method returns, preferring the machine's own label
    /// (`Service`) over NetBIOS, then mDNS and LLMNR names.
    pub fn name(&self, ip: IpAddr) -> Option<(String, Via)> {
        let found: Vec<(Via, String)> = thread::scope(|scope| {
            #[expect(
                clippy::needless_collect,
                reason = "perf-ok: every thread starts before the first join"
            )]
            let jobs: Vec<_> = METHODS
                .into_iter()
                .map(|via| scope.spawn(move || self.ask(via, ip).map(|name| (via, name))))
                .collect();
            jobs.into_iter()
                .filter_map(|job| job.join().ok().flatten())
                .collect()
        });
        // Each method answers at most once, so the minimum is the first of a sort.
        found
            .into_iter()
            .min_by_key(|(via, _)| *via)
            .map(|(via, name)| (name, via))
    }

    fn ask(&self, via: Via, ip: IpAddr) -> Option<String> {
        let name = match via {
            Via::Service => SERVICES.iter().find_map(|service| {
                let targets = self.reverse(ip, self.ports.mdns, service)?;
                targets
                    .into_iter()
                    .find_map(|labels| match labels.as_slice() {
                        [instance, rest @ ..] if rest.len() >= 3 => Some(instance.clone()),
                        _ => None,
                    })
            })?,
            Via::NetBios => {
                let id = random_id();
                exchange(
                    SocketAddr::new(ip, self.ports.netbios),
                    &nbns::request(id),
                    self.timeout,
                    |bytes| nbns::computer_name(bytes, id),
                )?
            }
            Via::Mdns => host(self.reverse(ip, self.ports.mdns, &dns::reverse_name(ip))?)?,
            Via::Llmnr => host(self.reverse(ip, self.ports.llmnr, &dns::reverse_name(ip))?)?,
        };
        clean(&name)
    }

    /// A PTR question to the device itself, which answers for its own names.
    fn reverse(&self, ip: IpAddr, port: u16, name: &str) -> Option<Vec<Vec<String>>> {
        let id = random_id();
        let bytes = dns::question(&dns::Query {
            id,
            name: name.into(),
            recursion: false,
        })?;
        exchange(SocketAddr::new(ip, port), &bytes, self.timeout, |reply| {
            Some(dns::ptr_targets(reply, id)).filter(|targets| !targets.is_empty())
        })
    }
}

/// The host label of the first PTR target, e.g. `alice-pc` from `alice-pc.local`.
fn host(targets: Vec<Vec<String>>) -> Option<String> {
    targets
        .into_iter()
        .find_map(|labels| labels.into_iter().next())
        .filter(|label| !label.is_empty() && !label.starts_with('_'))
}

fn random_id() -> u16 {
    RandomState::new().build_hasher().finish() as u16
}

/// Send one datagram and return the first reply `accept` takes, within `timeout`.
/// The socket is connected, so only the addressed device's packets arrive.
fn exchange<T>(
    target: SocketAddr,
    request: &[u8],
    timeout: Duration,
    accept: impl Fn(&[u8]) -> Option<T>,
) -> Option<T> {
    let local = match target {
        SocketAddr::V4(_) => SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)),
        SocketAddr::V6(_) => SocketAddr::from((Ipv6Addr::UNSPECIFIED, 0)),
    };
    let socket = UdpSocket::bind(local).ok()?;
    socket.connect(target).ok()?;
    socket.send(request).ok()?;
    // Monotonic time from `stilra_sys`, so tests on the virtual clock skip it.
    let deadline = monotonic_ns().saturating_add(u64::try_from(timeout.as_nanos()).ok()?);
    let mut buffer = [0u8; 1500];
    loop {
        let left = Duration::from_nanos(deadline.checked_sub(monotonic_ns())?);
        socket
            .set_read_timeout(Some(left.max(Duration::from_millis(1))))
            .ok()?;
        match socket.recv(&mut buffer) {
            Ok(size) => {
                if let Some(found) = accept(&buffer[..size]) {
                    return Some(found);
                }
            }
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                return None;
            }
            // ICMP port unreachable surfaces as ConnectionRefused: nobody is listening.
            Err(_) => return None,
        }
    }
}
