//! Where the folder answers and at which address: the share guard's networks
//! while something is shared, else the local network from NetworkManager.
use super::{Availability, Lan, Sharing};
use files_ops::devices::sharing::{Reach, Reachable};
use std::net::IpAddr;

/// One network this computer is on, with its address there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Place {
    pub name: String,
    pub network: Option<Lan>,
    pub zerotier: bool,
    /// ZeroTier only: whether members need approval.
    pub private: bool,
    pub address: Option<IpAddr>,
    /// The share answers there now.
    pub reaches: bool,
}

/// IPv4 first; IPv6 link-local addresses need a zone no URL carries.
fn usable(addresses: &[IpAddr]) -> Option<IpAddr> {
    let link_local = |ip: &IpAddr| matches!(ip, IpAddr::V6(v6) if v6.is_unicast_link_local());
    addresses.iter().find(|ip| !link_local(ip)).copied()
}

/// The host part of an address: IPv6 in brackets.
pub(super) fn host(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => format!("[{v6}]"),
    }
}

impl Place {
    fn from(row: &Reachable, share: &str) -> Self {
        Self {
            name: row.name.clone(),
            network: row.network.clone(),
            zerotier: row.kind == Reach::ZeroTier,
            private: row.zerotier_private == Some(true),
            address: usable(&row.addresses),
            reaches: row.shares.iter().any(|s| s == share),
        }
    }
}

impl Sharing {
    /// The guard's networks, else the current local network.
    pub(super) fn places(&self) -> Vec<Place> {
        let share = self.share_name().unwrap_or_default();
        if let Some(rows) = self
            .status
            .as_ref()
            .and_then(|s| s.people.networks.as_ref())
        {
            return rows.iter().map(|row| Place::from(row, share)).collect();
        }
        // The guard is down: the local network and, from the helper's
        // read-only inspect, the ZeroTier networks joined. Neither has an
        // address to show or reaches a share yet.
        let seen = self
            .status
            .iter()
            .flat_map(|s| &s.people.zerotier_seen)
            .map(|seen| Place {
                name: seen.name.clone(),
                network: Some(seen.network.clone()),
                zerotier: true,
                private: seen.private,
                address: None,
                reaches: false,
            });
        self.here
            .iter()
            .map(|here| Place {
                name: here.name.clone(),
                network: Some(here.network.clone()),
                zerotier: false,
                private: false,
                address: usable(&here.addresses),
                reaches: false,
            })
            .chain(seen)
            .collect()
    }

    /// The network named in Address: the current local network when the
    /// share answers there, else the first network that reaches it.
    pub(super) fn main_place(&self) -> Option<Place> {
        let places = self.places();
        let here = |p: &Place| {
            self.here
                .as_ref()
                .is_some_and(|h| p.network.as_ref() == Some(&h.network))
        };
        let addressed = |p: &&Place| p.address.is_some();
        places
            .iter()
            .filter(addressed)
            .find(|p| p.reaches && here(p))
            .or_else(|| places.iter().filter(addressed).find(|p| p.reaches))
            .or_else(|| places.iter().filter(addressed).find(|p| here(p)))
            .cloned()
    }

    /// This computer as other devices reach it: an IP, else its name.
    pub(super) fn main_host(&self) -> String {
        match self.main_place().and_then(|p| p.address) {
            Some(ip) => host(ip),
            None => self
                .status
                .as_ref()
                .map(|s| s.host.clone())
                .unwrap_or_default(),
        }
    }

    /// Other networks that reach the share, by name, with their address.
    pub(super) fn other_places(&self) -> Vec<(String, IpAddr)> {
        let main = self.main_place();
        self.places()
            .into_iter()
            .filter(|p| p.reaches && Some(p) != main.as_ref())
            .filter_map(|p| Some((p.name, p.address?)))
            .collect()
    }

    /// The Windows form: IPv4 or the computer's name.
    pub(super) fn windows_host(&self) -> String {
        match self.main_place().and_then(|p| p.address) {
            Some(IpAddr::V4(v4)) => v4.to_string(),
            _ => self
                .status
                .as_ref()
                .map(|s| s.host.clone())
                .unwrap_or_default(),
        }
    }

    /// Shared, but not answering on the current local network: as the guard
    /// reports it, else by the private mark before it reports anything.
    pub(super) fn not_here(&self) -> bool {
        let Some(here) = self.here.as_ref().filter(|_| self.shared()) else {
            return false;
        };
        match self
            .status
            .as_ref()
            .and_then(|s| s.people.networks.as_ref())
        {
            Some(_) => self
                .places()
                .iter()
                .any(|p| p.network.as_ref() == Some(&here.network) && !p.reaches),
            None => !self.trusted(&here.network) && self.availability() == Availability::Private,
        }
    }

    /// ZeroTier networks the guard sees, for "Only ‹name›".
    pub(super) fn zerotier(&self) -> Vec<Place> {
        self.places()
            .into_iter()
            .filter(|p| p.zerotier && p.network.is_some())
            .collect()
    }

    /// A network's display name, from private marks, the guard or NetworkManager.
    pub(super) fn network_name(&self, network: &Lan) -> Option<String> {
        let trusted = self
            .status
            .as_ref()
            .and_then(|s| s.people.trusted.iter().find(|t| &t.network == network))
            .map(|t| t.name.clone());
        trusted
            .or_else(|| {
                self.places()
                    .into_iter()
                    .find(|p| p.network.as_ref() == Some(network))
                    .map(|p| p.name)
            })
            .or_else(|| {
                let here = self.here.as_ref().filter(|h| &h.network == network)?;
                Some(here.name.clone())
            })
            .filter(|name| !name.is_empty())
    }

    /// Marked private here, or a ZeroTier network whose members need approval.
    pub(super) fn private_network(&self, network: &Lan) -> bool {
        self.trusted(network)
            || self
                .places()
                .iter()
                .any(|p| p.zerotier && p.private && p.network.as_ref() == Some(network))
    }
}
