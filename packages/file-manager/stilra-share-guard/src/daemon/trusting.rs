//! Local networks owners trusted: which are open now, recording a new
//! entry's fingerprint and router key, and asking routers to prove their
//! key again on each new connection. Router answers arrive through
//! [`Jobs`]; until a pinned router answered, its network stays closed.
use std::{collections::BTreeMap, io, net::IpAddr, path::Path};
use stilra_network::{ActiveConnection, ActiveNetworks, Kind};
use stilra_os::AtomicWrite;
use stilra_samba_admin::{
    Network,
    devices::now,
    fingerprint::{Anchor, Compared, Fingerprint, Router, stable},
    trust::{self, Trusted},
    uid_of, view,
};
use stilra_share_guard::{
    anchor::{self, Method, Verdict},
    limits,
    notice::Notice,
};

use super::{
    aging::Aging, jobs::Jobs, probe, react::with_lock, retry::Retry, sightings::Sightings,
    state::Guard,
};
use crate::tools;

/// A router's answer holds for one connection: reconnecting asks again.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Ask {
    interface: String,
    /// NetworkManager's active connection path.
    connection: String,
    router: IpAddr,
    method: Method,
}

/// An entry to complete with the fingerprint it was seen with.
type Record = (u32, Network, Fingerprint);

pub struct Trusting {
    probes: Jobs<Ask, Option<Anchor>>,
    /// `None` while asking; then what the router proved.
    proofs: BTreeMap<Ask, Option<Option<Anchor>>>,
    records: BTreeMap<Ask, Vec<Record>>,
    /// Failed attempts per connection and router.
    failures: BTreeMap<Ask, u32>,
    sightings: Sightings,
    aging: Aging<Ask>,
    /// Pauses between attempts while a router's proof keeps failing.
    pub pause: Retry,
    /// When each owner last heard that a network looks different.
    told: BTreeMap<(u32, String), u64>,
}

impl Trusting {
    pub fn new() -> io::Result<Self> {
        Ok(Self {
            probes: Jobs::new("share-anchor", 4)?,
            proofs: BTreeMap::new(),
            records: BTreeMap::new(),
            failures: BTreeMap::new(),
            sightings: Sightings::default(),
            aging: Aging::default(),
            pause: Retry::new()?,
            told: BTreeMap::new(),
        })
    }

    pub fn probes(&self) -> &Jobs<Ask, Option<Anchor>> {
        &self.probes
    }

    /// The helper changed something, maybe a new trust: routers whose
    /// attempts failed are asked again from the start.
    pub fn retry(&mut self) {
        self.proofs.retain(|_, proof| !matches!(proof, Some(None)));
        self.failures.clear();
    }

    /// The pause ended: expired proofs and failed attempts with tries left
    /// are asked again.
    pub fn retry_failed(&mut self) -> io::Result<()> {
        self.pause.expired()?;
        if let Some(next) = self.aging.expire(now(), &mut self.proofs) {
            self.pause.after(next);
        }
        self.again();
        Ok(())
    }

    fn again(&mut self) {
        let failures = &self.failures;
        self.proofs.retain(|ask, proof| {
            !matches!(proof, Some(None))
                || failures
                    .get(ask)
                    .is_none_or(|n| *n >= limits::PROBE_ATTEMPTS)
        });
    }

    fn failed(&mut self, ask: &Ask) {
        let count = self.failures.entry(ask.clone()).or_default();
        *count += 1;
        if *count < limits::PROBE_ATTEMPTS {
            self.pause.failed();
        } else {
            self.aging.give_up(ask);
        }
    }
}

fn fingerprint(connection: &ActiveConnection) -> Fingerprint {
    let routers = connection.gateways.iter().take(2).map(|gateway| Router {
        ip: gateway.ip,
        mac: gateway.mac.map(|mac| mac.0),
    });
    let prefixes = connection
        .prefixes
        .iter()
        .map(|prefix| (prefix.network(), prefix.bits()))
        .filter(|(ip, _)| stable(*ip) && !matches!(ip, IpAddr::V4(v4) if v4.is_link_local()));
    Fingerprint {
        routers: routers.collect(),
        dhcp: connection.dhcp_server,
        prefixes: prefixes.take(16).collect(),
        lldp: connection.lldp.clone(),
    }
}

/// Complete `network`'s entry for `owner`, unless the owner changed it meanwhile.
fn record(owner: u32, network: &Network, seen: Fingerprint, anchor: Anchor) -> io::Result<()> {
    with_lock(|| {
        let path = trust::path(owner);
        let bytes = stilra_sys::fs::read_regular_limited(Path::new(&path), 1 << 20)?;
        let mut list = trust::decode(&bytes).ok_or(io::ErrorKind::InvalidData)?;
        let Some(entry) = list
            .iter_mut()
            .find(|e| &e.network == network && e.seen.is_none())
        else {
            return Ok(());
        };
        entry.seen = Some((seen, anchor));
        let text = trust::encode(&list).ok_or(io::ErrorKind::InvalidData)?;
        AtomicWrite::private(&path).write(text.as_bytes())?;
        view::publish()
    })
}

impl Guard {
    /// Per owner, the trusted networks private shares may use right now.
    pub(super) fn open_networks(&mut self, active: &ActiveNetworks) -> BTreeMap<u32, Vec<Network>> {
        let connections: Vec<ActiveConnection> = active
            .known()
            .unwrap_or_default()
            .iter()
            .filter(|c| matches!(c.kind, Kind::Wifi | Kind::Ethernet) && !c.tunnel)
            .cloned()
            .collect();
        // Answers for connections that ended are forgotten.
        let live = |ask: &Ask| {
            connections
                .iter()
                .any(|c| c.path == ask.connection && c.interface.as_deref() == Some(&ask.interface))
        };
        self.trusting.proofs.retain(|ask, _| live(ask));
        self.trusting.aging.retain(live);
        let owners: std::collections::BTreeSet<u32> = self
            .exports
            .iter()
            .filter_map(|e| uid_of(&e.owner))
            .collect();
        let mut open = BTreeMap::new();
        for owner in owners {
            let list = std::fs::read(trust::path(owner))
                .ok()
                .and_then(|bytes| trust::decode(&bytes))
                .unwrap_or_default();
            let mut networks = Vec::new();
            for connection in &connections {
                let identity = connection.identity();
                let Some(network) = identity.and_then(|i| Network::parse(&i.key())) else {
                    continue;
                };
                for entry in list.iter().filter(|e| e.network == network) {
                    if self.judge(owner, entry, connection) {
                        networks.push(network.clone());
                    }
                }
            }
            open.insert(owner, networks);
        }
        open
    }

    /// Whether `entry` opens `connection`; starts recording and proofs.
    fn judge(&mut self, owner: u32, entry: &Trusted, connection: &ActiveConnection) -> bool {
        let Some(interface) = connection.interface.clone() else {
            return false;
        };
        let seen = fingerprint(connection);
        let settled = connection.activated;
        let ask = |router: IpAddr, method: Method| Ask {
            interface: interface.clone(),
            connection: connection.path.clone(),
            router,
            method,
        };
        let pinned = entry.seen.as_ref().and_then(|(recorded, anchor)| {
            let router = recorded.routers.first()?.ip;
            Some((ask(router, Method::for_anchor(anchor)?), recorded))
        });
        // An expired proof still counts while the router is asked again.
        if let Some((key, _)) = pinned.as_ref()
            && self.trusting.aging.is_stale(key)
        {
            self.ask(key.clone());
        }
        let proof = pinned
            .as_ref()
            .and_then(|(key, _)| match self.trusting.proofs.get(key) {
                Some(Some(answer)) => Some(answer),
                _ => self.trusting.aging.stale(key),
            });
        match anchor::verdict(entry, &seen, settled, proof) {
            Verdict::Open(_) => true,
            Verdict::Record => {
                if anchor::recordable(&seen, settled) {
                    let key = ask(seen.routers[0].ip, Method::Any);
                    self.record_later(key, (owner, entry.network.clone(), seen));
                }
                true
            }
            Verdict::Wait => {
                if let Some((key, recorded)) = pinned
                    && recorded.compare(&seen, settled) == Compared::Same
                {
                    self.ask(key);
                }
                false
            }
            Verdict::Different => {
                self.tell_different(owner, entry);
                false
            }
        }
    }

    fn record_later(&mut self, key: Ask, entry: Record) {
        // A failed attempt records nothing: the router is asked again.
        if let Some(Some(Some(anchor))) = self.trusting.proofs.get(&key) {
            let anchor = anchor.clone();
            self.write_record(entry, anchor, &key.connection);
            return;
        }
        let list = self.trusting.records.entry(key.clone()).or_default();
        if !list.iter().any(|(o, n, _)| (o, n) == (&entry.0, &entry.1)) {
            list.push(entry);
        }
        self.ask(key);
    }

    fn write_record(&mut self, entry: Record, anchor: Anchor, connection: &str) {
        let (owner, network, seen) = entry;
        let sighted = self.trusting.sightings.confirm(
            now(),
            owner,
            &network.to_string(),
            &seen,
            &anchor,
            connection,
        );
        if !sighted {
            return;
        }
        if record(owner, &network, seen, anchor).is_err() {
            tools::journal(
                "stilra-share-guard",
                "couldn't record a trusted network",
                &[],
            );
        }
        self.dirty = true;
    }

    fn ask(&mut self, key: Ask) {
        if self.trusting.proofs.contains_key(&key) {
            return;
        }
        self.trusting.proofs.insert(key.clone(), None);
        let (router, interface, method) = (key.router, key.interface.clone(), key.method.clone());
        let job = move || probe::prove(router, &interface, &method);
        if self.trusting.probes.run(key.clone(), job, || None).is_err() {
            self.trusting.proofs.remove(&key);
        }
    }

    /// Routers that answered.
    pub fn probes_ready(&mut self) -> io::Result<()> {
        for (key, answer) in self.trusting.probes.answers()? {
            if answer.is_none() {
                self.trusting.failed(&key);
                self.trusting.proofs.insert(key, Some(None));
                self.dirty = true;
                continue;
            }
            self.trusting.failures.remove(&key);
            self.trusting.aging.proved(&key, now());
            self.trusting.pause.after(limits::REPROBE_SECS);
            // A key proven at trust time also counts for this connection.
            if let Some(method) = answer.as_ref().and_then(Method::for_anchor) {
                let verify = Ask {
                    method,
                    ..key.clone()
                };
                self.trusting.aging.proved(&verify, now());
                self.trusting.proofs.insert(verify, Some(answer.clone()));
            }
            self.trusting
                .proofs
                .insert(key.clone(), Some(answer.clone()));
            for entry in self.trusting.records.remove(&key).unwrap_or_default() {
                self.write_record(
                    entry,
                    answer.clone().unwrap_or(Anchor::None),
                    &key.connection,
                );
            }
            self.dirty = true;
        }
        Ok(())
    }

    fn tell_different(&mut self, owner: u32, entry: &Trusted) {
        let at = now();
        let told = &mut self.trusting.told;
        told.retain(|_, then| at.saturating_sub(*then) < limits::NOTICE_SECS);
        let key = (owner, entry.network.to_string());
        if told.contains_key(&key) || told.len() >= limits::TRACKED_SOURCES {
            return;
        }
        told.insert(key, at);
        let text = format!("trusted network {} looks different", entry.network);
        tools::journal("stilra-share-guard", &text, &[]);
        self.notify(owner, &Notice::network_changed(&entry.name));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask() -> Ask {
        Ask {
            interface: "eth0".into(),
            connection: "/c/1".into(),
            router: "192.168.1.1".parse().unwrap(),
            method: Method::Tls(vec![1]),
        }
    }

    #[test]
    fn a_failed_proof_is_asked_again_a_bounded_number_of_times() {
        let mut trusting = Trusting::new().unwrap();
        let key = ask();
        for attempt in 1..=limits::PROBE_ATTEMPTS {
            trusting.proofs.insert(key.clone(), Some(None));
            trusting.failed(&key);
            trusting.again();
            let asked_again = !trusting.proofs.contains_key(&key);
            assert_eq!(asked_again, attempt < limits::PROBE_ATTEMPTS, "{attempt}");
        }
        // A trust change starts over.
        trusting.retry();
        assert!(trusting.failures.is_empty() && trusting.proofs.is_empty());
    }
}
