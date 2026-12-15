//! Ask one device for the name it announces: DNS-SD instance names, NetBIOS
//! node status, mDNS and LLMNR reverse lookups sent straight to the device,
//! and reverse DNS through this machine's own loopback resolver.
//!
//! Everything is a unicast UDP question to one ZeroTier address. Nothing
//! multicasts, and no private address is sent to an outside resolver.
//! Answers are unauthenticated, so the caller treats them as display hints.
mod dns;
mod nbns;
#[cfg(test)]
mod tests;

use std::{
    collections::hash_map::RandomState,
    hash::{BuildHasher, Hasher},
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket},
    path::Path,
    thread,
    time::Duration,
};

use super::{
    clock::Moment,
    names::{Via, clean},
};

const SERVICES: [&str; 2] = ["_device-info._tcp.local", "_smb._tcp.local"];

#[derive(Clone, Copy)]
pub(super) struct Ports {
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

pub(super) struct Lookup {
    pub ports: Ports,
    pub resolvers: Vec<SocketAddr>,
    pub timeout: Duration,
}

impl Lookup {
    pub(super) fn system() -> Self {
        Self {
            ports: Ports::default(),
            resolvers: loopback_resolvers(Path::new("/etc/resolv.conf")),
            timeout: Duration::from_millis(700),
        }
    }

    /// The best name any method returns, preferring the machine's own label
    /// (`Service`) over NetBIOS, then mDNS, LLMNR and reverse DNS names.
    pub(super) fn name(&self, ip: IpAddr) -> Option<(String, Via)> {
        let mut found: Vec<(Via, String)> = thread::scope(|scope| {
            let jobs: Vec<_> = [Via::Service, Via::NetBios, Via::Mdns, Via::Llmnr, Via::Dns]
                .into_iter()
                .map(|via| scope.spawn(move || self.ask(via, ip).map(|name| (via, name))))
                .collect();
            jobs.into_iter()
                .filter_map(|job| job.join().ok().flatten())
                .collect()
        });
        found.sort_by_key(|(via, _)| *via);
        found.into_iter().next().map(|(via, name)| (name, via))
    }

    fn ask(&self, via: Via, ip: IpAddr) -> Option<String> {
        let name = match via {
            Via::Service => SERVICES.iter().find_map(|service| {
                let targets = self.reverse(ip, self.ports.mdns, service, false)?;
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
            Via::Mdns => host(self.reverse(ip, self.ports.mdns, &dns::reverse_name(ip), false)?)?,
            Via::Llmnr => {
                host(self.reverse(ip, self.ports.llmnr, &dns::reverse_name(ip), false)?)?
            }
            Via::Dns => self.resolvers.iter().find_map(|resolver| {
                let id = random_id();
                let query = dns::Query {
                    id,
                    name: dns::reverse_name(ip),
                    recursion: true,
                };
                let bytes = dns::question(&query)?;
                let targets = exchange(*resolver, &bytes, self.timeout, |reply| {
                    Some(dns::ptr_targets(reply, id)).filter(|t| !t.is_empty())
                })?;
                host(targets)
            })?,
        };
        clean(&name)
    }

    fn reverse(
        &self,
        ip: IpAddr,
        port: u16,
        name: &str,
        recursion: bool,
    ) -> Option<Vec<Vec<String>>> {
        let id = random_id();
        let bytes = dns::question(&dns::Query {
            id,
            name: name.into(),
            recursion,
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
    let deadline = Moment::now() + timeout;
    let mut buffer = [0u8; 1500];
    loop {
        let left = deadline.checked_duration_since(Moment::now())?;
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

/// Loopback `nameserver` lines only, at most three. Anything else could carry a
/// private ZeroTier address to a resolver outside this machine.
pub(super) fn loopback_resolvers(file: &Path) -> Vec<SocketAddr> {
    let Ok(text) = std::fs::read_to_string(file) else {
        return vec![];
    };
    text.lines()
        .filter_map(|line| line.trim().strip_prefix("nameserver"))
        .filter_map(|rest| rest.trim().parse::<IpAddr>().ok())
        .filter(|ip| ip.is_loopback())
        .map(|ip| SocketAddr::new(ip, 53))
        .take(3)
        .collect()
}
