//! What the guard knows and how it brings the firewall and the connection
//! check's view in line with it.
use std::{collections::BTreeMap, io};
use stilra_dbus::Connection;
use stilra_network::Network as Manager;
use stilra_os::AtomicWrite;
use stilra_samba_admin::{
    Export,
    devices::{self, Device},
    people::Person,
    uid_of,
};
use stilra_share_guard::{
    defense::Defense,
    firewall::{self, Backend, Drop},
    pairs::{self, Observed, Share},
    runtime::{ALLOWED, Allowed, WSDD},
};

use super::{
    disk::{pinned, read_bans},
    jobs::Jobs,
    observe::{self, Joined},
    retry::Retry,
    trusting::Trusting,
};

/// A new-device notice waiting for the device's name.
#[derive(Clone)]
pub struct Pending {
    pub owner: u32,
    pub person: String,
    pub account: String,
    pub source: stilra_share_guard::defense::Source,
    pub notify: bool,
}

pub struct Guard {
    pub backend: Backend,
    pub bus: Connection,
    pub manager: Manager,
    pub defense: Defense,
    /// Temporary blocks, when they end in Unix seconds and the device whose
    /// failures caused them (a LAN device is blocked by address and IP).
    pub blocks: Vec<(Device, u64, Device)>,
    /// Pinned devices as of the last reload: a new one was just allowed.
    pub pinned: std::collections::BTreeSet<Device>,
    /// When each new device last reached its owner, to tell once per while.
    pub told: std::collections::BTreeMap<(String, Device), u64>,
    pub exports: Vec<Export>,
    pub people: Vec<Person>,
    pub allowed: Allowed,
    pub(super) joined: Option<Vec<Joined>>,
    /// Gateways whose neighbour entries decide an Ethernet identity.
    pub gateways: Vec<String>,
    /// Gateways already probed since the links last changed.
    probed: std::collections::BTreeSet<std::net::IpAddr>,
    /// Numbers notice files within one second.
    pub notices: u64,
    /// ZeroTier networks with an active bridge, from their saved settings.
    bridged: std::collections::BTreeSet<u64>,
    /// The networks owners last saw.
    reach: Option<Vec<stilra_samba_admin::reach::Reachable>>,
    /// New LAN devices waiting for their announced name.
    pub names: Jobs<Pending, Option<String>>,
    /// Trusted local networks: fingerprints and router proofs.
    pub trusting: Trusting,
    /// Pauses between attempts while the firewall refuses updates.
    pub retry: Retry,
    pub dirty: bool,
}

impl Guard {
    pub fn start(backend: Backend) -> io::Result<Self> {
        // Owners' views catch up with anything written while the guard was away.
        let _ = stilra_samba_admin::view::publish();
        let mut bus = Connection::system()?;
        let manager = Manager::attach(&mut bus)?;
        Ok(Self {
            backend,
            bus,
            manager,
            // Unreadable bans stop the guard, and with it every connection.
            defense: Defense::new(read_bans().ok_or(io::ErrorKind::InvalidData)?),
            blocks: Vec::new(),
            pinned: pinned(),
            told: Default::default(),
            exports: Vec::new(),
            people: Vec::new(),
            allowed: Allowed::default(),
            joined: None,
            gateways: Vec::new(),
            probed: Default::default(),
            notices: 0,
            names: Jobs::new("share-names", 4)?,
            trusting: Trusting::new()?,
            retry: Retry::new()?,
            reach: None,
            bridged: Default::default(),
            dirty: true,
        })
    }

    pub fn bus_ready(&mut self) -> io::Result<()> {
        for mut message in self.bus.poll_read()? {
            self.manager.dispatch(&mut self.bus, &mut message)?;
            self.dirty |= self.manager.identity_changed();
        }
        Ok(())
    }

    /// The helper changed shares, trust or bans.
    pub fn reload(&mut self) {
        let now = pinned();
        let allowed: Vec<Device> = now.difference(&self.pinned).copied().collect();
        self.pinned = now;
        let mut strikes = false;
        for device in &allowed {
            self.blocks.retain(|(_, _, cause)| cause != device);
            strikes |= self.defense.release(device);
        }
        if let Some(bans) = read_bans() {
            merge_reload_bans(&mut self.defense, &mut self.blocks, bans);
        }
        if strikes {
            self.save_bans();
        }
        self.trusting.retry();
        self.dirty = true;
    }

    /// A ZeroTier network was joined, left or changed type or bridging.
    pub fn zerotier_changed(&mut self, bridged: std::collections::BTreeSet<u64>) {
        self.bridged = bridged;
        self.joined = None;
        self.dirty = true;
    }

    pub fn links_changed(&mut self, lines: &[Vec<u8>]) {
        for line in lines {
            let text = String::from_utf8_lossy(line);
            let neighbour = !text.contains(" inet") && !text.contains(" link/");
            if !neighbour {
                // Links or addresses changed: ZeroTier may have too.
                self.joined = None;
                self.probed.clear();
                self.dirty = true;
            } else if text
                .split_whitespace()
                // perf-ok: small bounded `gateways`; linear scan beats building an index
                .any(|word| self.gateways.iter().any(|g| g == word))
            {
                // Only a gateway's entry identifies a link; other churn is ignored.
                self.dirty = true;
            }
        }
    }

    pub fn settle(&mut self) -> io::Result<()> {
        if self.dirty {
            self.refresh()?;
        }
        Ok(())
    }

    /// Recompute everything and replace the firewall sets in one go.
    pub fn refresh(&mut self) -> io::Result<()> {
        self.dirty = false;
        // Unreadable shares mean nothing is reachable, not the last good set.
        self.exports = stilra_samba_admin::exports().unwrap_or_default();
        self.people = stilra_samba_admin::people().unwrap_or_default();
        if self.joined.is_none() {
            self.joined = observe::zerotier();
        }
        let active = self.manager.active_networks();
        self.gateways = active
            .known()
            .unwrap_or_default()
            .iter()
            .flat_map(|c| c.gateways.iter().map(|g| g.ip.to_string()))
            .collect();
        probe_gateways(&active, &mut self.probed);
        let observed = observe::observed(&active, self.joined.as_deref());
        let trust = self.open_networks(&active);
        let owners: BTreeMap<_, _> = self
            .exports
            .iter()
            .filter_map(|e| Some((e.name.clone(), uid_of(&e.owner)?)))
            .collect();
        let shares: Vec<Share<'_>> = self
            .exports
            .iter()
            .filter(|e| !e.people().is_empty())
            .filter_map(|e| {
                Some(Share {
                    name: &e.name,
                    owner: *owners.get(&e.name)?,
                    available: &e.available,
                })
            })
            .collect();
        let shares_allowed = pairs::allowed(&shares, &trust, &observed);
        let zerotier = match &observed {
            Observed::Known(_) => self
                .joined
                .iter()
                .flatten()
                .map(|j| (j.link.interface.clone(), j.id))
                .collect(),
            Observed::Unknown => BTreeMap::new(),
        };
        self.allowed = Allowed {
            shares: shares_allowed,
            zerotier,
            bridged: self.bridged.clone(),
        };
        AtomicWrite::new(ALLOWED)
            .mode(0o600)
            .write(self.allowed.encode().as_bytes())?;
        // Windows discovery follows the same interfaces; rewritten only when
        // they change, since a change restarts it.
        let lines = self.allowed.interface_lines();
        if std::fs::read_to_string(WSDD).ok().as_deref() != Some(lines.as_str()) {
            AtomicWrite::new(WSDD).mode(0o644).write(lines.as_bytes())?;
        }
        let reach = observe::reach(&active, self.joined.as_deref(), &self.allowed);
        if self.reach.as_ref() != Some(&reach) {
            if let Some(text) = stilra_samba_admin::reach::encode(&reach) {
                AtomicWrite::private(stilra_samba_admin::reach::REACH).write(text.as_bytes())?;
                let _ = stilra_samba_admin::view::publish();
            }
            self.reach = Some(reach);
        }
        self.firewall();
        Ok(())
    }

    /// A refused update never stops the guard: the allow sets are emptied
    /// (closed), and the update is tried again after a growing pause.
    fn firewall(&mut self) {
        if self.apply_firewall().is_ok() {
            self.retry.succeeded();
            return;
        }
        let closed = firewall::close_allows(self.backend);
        let ended = super::apply(self.backend, &closed).is_ok();
        self.retry.failed();
        let text = format!(
            "the firewall refused an update; shares stay {} and it retries in {}s",
            if ended { "closed" } else { "as they were" },
            self.retry.secs()
        );
        super::tools::journal("stilra-share-guard", &text, &[]);
    }

    /// The pause before another router proof ended.
    pub fn probes_retry_due(&mut self) -> io::Result<()> {
        self.trusting.retry_failed()?;
        self.dirty = true;
        Ok(())
    }

    /// The pause ended: recompute and write again.
    pub fn retry_due(&mut self) -> io::Result<()> {
        self.retry.expired()?;
        self.dirty = true;
        Ok(())
    }

    /// Bans and allows go in separate transactions, bans first, so a refused
    /// allow list never keeps a ban from applying.
    pub fn apply_firewall(&mut self) -> io::Result<()> {
        let now = devices::now();
        let drops = collect_drops(&self.defense.bans.banned, &mut self.blocks, now);
        let networks: Vec<u64> = self.allowed.zerotier.values().copied().collect();
        let union = pairs::union(&self.allowed.shares);
        let scripts = firewall::scripts(self.backend, &drops, &networks, &union);
        #[expect(clippy::needless_collect, reason = "perf-ok: every script applies")]
        let results: Vec<_> = scripts
            .iter()
            .map(|s| super::apply(self.backend, s))
            .collect();
        results.into_iter().collect()
    }
}

/// Build the deduplicated drop list for the firewall, pruning expired and
/// permanently banned entries from `blocks` so a temporary block can never
/// downgrade a permanent ban or produce duplicate ipset additions.
pub(super) fn collect_drops(
    banned: &[stilra_samba_admin::devices::Entry],
    blocks: &mut Vec<(Device, u64, Device)>,
    now: u64,
) -> Vec<Drop> {
    let mut permanent = std::collections::BTreeSet::new();
    for entry in banned {
        if let Some(device) = Device::parse(&entry.key) {
            permanent.insert(device);
        }
    }
    blocks.retain(|(device, until, _)| *until > now && !permanent.contains(device));
    let mut temporary: BTreeMap<Device, u64> = BTreeMap::new();
    for (device, until, _) in blocks.iter() {
        let secs = *until - now;
        temporary
            .entry(*device)
            .and_modify(|current| *current = (*current).max(secs))
            .or_insert(secs);
    }
    let mut drops: Vec<Drop> = permanent
        .into_iter()
        .map(|device| Drop { device, secs: None })
        .collect();
    drops.extend(temporary.into_iter().map(|(device, secs)| Drop {
        device,
        secs: Some(secs),
    }));
    drops
}

/// One datagram makes the kernel resolve a gateway that has no neighbour
/// entry yet; the resulting neighbour event triggers a refresh. Each gateway
/// is probed once until the links change again.
fn probe_gateways(
    active: &stilra_network::ActiveNetworks,
    probed: &mut std::collections::BTreeSet<std::net::IpAddr>,
) {
    for connection in active.known().unwrap_or_default() {
        for gateway in connection.gateways.iter().filter(|g| g.mac.is_none()) {
            if !probed.insert(gateway.ip) {
                continue;
            }
            let target = match gateway.ip {
                // A link-local router is only reachable through its interface.
                std::net::IpAddr::V6(v6) if v6.is_unicast_link_local() => {
                    let Some(scope) = connection.interface.as_deref().and_then(index) else {
                        continue;
                    };
                    std::net::SocketAddrV6::new(v6, 9, 0, scope).into()
                }
                ip => std::net::SocketAddr::new(ip, 9),
            };
            let bind = if target.is_ipv4() {
                "0.0.0.0:0"
            } else {
                "[::]:0"
            };
            if let Ok(socket) = std::net::UdpSocket::bind(bind) {
                let _ = socket.send_to(&[], target);
            }
        }
    }
}

fn index(interface: &str) -> Option<u32> {
    let path = std::path::Path::new("/sys/class/net")
        .join(interface)
        .join("ifindex");
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}

/// Adopt reloaded bans from disk and immediately prune any temporary blocks
/// superseded by a permanent ban.
pub(super) fn merge_reload_bans(
    defense: &mut Defense,
    blocks: &mut Vec<(Device, u64, Device)>,
    bans: stilra_samba_admin::devices::Bans,
) {
    defense.merge(bans);
    blocks.retain(|(device, _, _)| !defense.bans.is_banned(device));
}

#[cfg(test)]
mod tests {
    use super::*;
    use stilra_samba_admin::devices::{Bans, Entry, Reason};

    #[test]
    fn collect_drops_prunes_banned_and_expired_blocks_and_deduplicates() {
        let mac = Device::Mac([2, 0, 0, 0, 0, 9]);
        let ip_banned = Device::Ip("192.0.2.9".parse().unwrap());
        let ip_temp = Device::Ip("192.0.2.20".parse().unwrap());
        let ip_expired = Device::Ip("192.0.2.30".parse().unwrap());

        let banned = vec![
            Entry {
                key: mac.to_string(),
                reason: Reason::Source,
                at: 100,
                owner: None,
            },
            Entry {
                key: ip_banned.to_string(),
                reason: Reason::Source,
                at: 100,
                owner: None,
            },
        ];
        let now = 1_000;
        let mut blocks = vec![
            (mac, now + 600, mac),
            (ip_expired, now, ip_expired),
            (ip_temp, now + 300, ip_temp),
            (ip_temp, now + 900, ip_temp),
        ];

        let drops = collect_drops(&banned, &mut blocks, now);

        // Banned and expired blocks must be pruned from state.
        assert!(blocks.iter().all(|(d, _, _)| *d == ip_temp));
        // Permanent bans stay permanent and temporary duplicates keep the max timeout.
        assert_eq!(
            drops,
            vec![
                Drop {
                    device: mac,
                    secs: None,
                },
                Drop {
                    device: ip_banned,
                    secs: None,
                },
                Drop {
                    device: ip_temp,
                    secs: Some(900),
                },
            ]
        );
    }

    #[test]
    fn merge_reload_bans_prunes_newly_banned_devices_from_blocks() {
        let mac = Device::Mac([2, 0, 0, 0, 0, 9]);
        let other = Device::Ip("192.0.2.44".parse().unwrap());
        let mut defense = Defense::new(Bans::default());
        let mut blocks = vec![(mac, 2_000, mac), (other, 2_000, other)];

        let reloaded = Bans {
            banned: vec![Entry {
                key: mac.to_string(),
                reason: Reason::Source,
                at: 1_500,
                owner: None,
            }],
            strikes: Vec::new(),
        };
        merge_reload_bans(&mut defense, &mut blocks, reloaded);

        assert!(defense.bans.is_banned(&mac));
        assert_eq!(blocks, vec![(other, 2_000, other)]);
    }
}
