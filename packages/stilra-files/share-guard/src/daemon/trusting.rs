//! Local networks owners trusted: which are open now, recording a new
//! entry's fingerprint and router key, and asking routers to prove their
//! key again on each new connection. Router answers arrive through
//! [`Jobs`]; until a pinned router answered, its network stays closed.
use std::{collections::BTreeMap, io, net::IpAddr};
use stilra_network::{ActiveConnection, ActiveNetworks, Kind};
use stilra_samba_admin::{
    Network,
    devices::now,
    fingerprint::{Anchor, Compared, Fingerprint},
    trust::{self, Trusted},
    uid_of,
};
use stilra_share_guard::{
    anchor::{self, Method, Verdict},
    limits,
    notice::Notice,
};

use super::recording::{fingerprint, forget_pending, record, stale};
use super::{aging::Aging, jobs::Jobs, probe, retry::Retry, sightings::Sightings, state::Guard};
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
/// The last flag: trusted just now, not a legacy entry.
type Record = (u32, Network, Fingerprint, bool);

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
        self.aging.forget_stale();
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

    /// The router's answer failed as often as the cap allows.
    fn gave_up(&self, ask: &Ask) -> bool {
        self.failures
            .get(ask)
            .is_some_and(|n| *n >= limits::PROBE_ATTEMPTS)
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
        // Built at most once; the connections do not change across owners.
        let live = std::cell::OnceCell::<Vec<String>>::new();
        for owner in owners {
            let list = std::fs::read(trust::path(owner))
                .ok()
                .and_then(|bytes| trust::decode(&bytes))
                .unwrap_or_default();
            let paths = live.get_or_init(|| connections.iter().map(|c| c.path.clone()).collect());
            if active.known().is_some()
                && list.iter().any(|e| stale(e, paths, now()))
                && forget_pending(owner, paths).is_ok()
            {
                // Granted on a connection that ended, or too long ago.
                self.dirty = true;
            }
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
                    self.record_later(key, (owner, entry.network.clone(), seen, false));
                }
                true
            }
            Verdict::Pending => {
                // Only the connection the owner trusted on may be pinned.
                if anchor::recordable(&seen, settled) && entry.open_to(&connection.path, now()) {
                    let key = ask(seen.routers[0].ip, Method::Any);
                    let gave_up = self.trusting.gave_up(&key);
                    self.record_later(key, (owner, entry.network.clone(), seen, true));
                    if gave_up {
                        self.tell_network(owner, entry, true);
                    }
                }
                false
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
                self.tell_network(owner, entry, false);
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
        if !list.iter().any(|(o, n, ..)| (o, n) == (&entry.0, &entry.1)) {
            list.push(entry);
        }
        self.ask(key);
    }

    fn write_record(&mut self, entry: Record, anchor: Anchor, connection: &str) {
        let (owner, network, seen, fresh) = entry;
        // No real key is empty: never record one.
        if matches!(&anchor, Anchor::Tls(key) if key.is_empty()) {
            return;
        }
        let sighted = self.trusting.sightings.confirm(
            now(),
            (owner, &network.to_string()),
            (&seen, &anchor),
            connection,
        );
        if !fresh && !sighted {
            return;
        }
        if record(owner, &network, seen, anchor, connection).is_err() {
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

    fn tell_network(&mut self, owner: u32, entry: &Trusted, unproven: bool) {
        let at = now();
        let told = &mut self.trusting.told;
        told.retain(|_, then| at.saturating_sub(*then) < limits::NOTICE_SECS);
        let key = (owner, entry.network.to_string());
        if told.contains_key(&key) || told.len() >= limits::TRACKED_SOURCES {
            return;
        }
        told.insert(key, at);
        let (what, notice) = if unproven {
            ("couldn't be checked", Notice::network_unproven(&entry.name))
        } else {
            ("looks different", Notice::network_changed(&entry.name))
        };
        let text = format!("trusted network {} {what}", entry.network);
        tools::journal("stilra-share-guard", &text, &[]);
        self.notify(owner, &notice);
    }
}

#[cfg(test)]
mod tests;
