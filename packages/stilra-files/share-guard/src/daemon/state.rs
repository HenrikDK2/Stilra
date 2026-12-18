//! What the guard knows and how it brings the firewall and the connection
//! check's view in line with it.
use std::{collections::BTreeMap, io};
use stilra_dbus::Connection;
use stilra_network::Network as Manager;
use stilra_os::AtomicWrite;
use stilra_samba_admin::{
    Export,
    devices::{self, Bans, Device},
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
    joined: Option<Vec<Joined>>,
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

/// `None` when the bans exist but cannot be read: never treat that as none.
pub fn read_bans() -> Option<Bans> {
    match std::fs::read(devices::BANS) {
        Ok(bytes) => Bans::decode(&bytes),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Some(Bans::default()),
        Err(_) => None,
    }
}

/// Every device pinned for any account.
fn pinned() -> std::collections::BTreeSet<Device> {
    let bytes = stilra_sys::fs::read_regular_limited(std::path::Path::new(devices::PINS), 1 << 20);
    let pins = bytes.ok().and_then(|b| devices::decode_pins(&b));
    pins.into_iter()
        .flatten()
        .flat_map(|(_, list)| list)
        .collect()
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
            self.defense.merge(bans);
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
        self.blocks.retain(|(_, until, _)| *until > now);
        let mut drops: Vec<Drop> = self
            .defense
            .bans
            .banned
            .iter()
            .filter_map(|e| {
                Some(Drop {
                    device: Device::parse(&e.key)?,
                    secs: None,
                })
            })
            .collect();
        drops.extend(self.blocks.iter().map(|(device, until, _)| Drop {
            device: *device,
            secs: Some(until - now),
        }));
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
