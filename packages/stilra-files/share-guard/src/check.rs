//! Samba runs this as root before each share connection (`root preexec`,
//! closing on failure). Nothing in the share is readable until it returns
//! success, so a device that is not pinned never gets a window. It also
//! narrows the firewall's union of networks to this share's availability.
use std::net::IpAddr;
use stilra_samba_admin::{
    devices::{Bans, Device, Pins},
    people::Person,
};

use super::{audit::CheckKind, runtime::Allowed, zerotier};

/// The kernel's neighbour entry for the client.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Neighbour {
    pub interface: String,
    pub mac: [u8; 6],
}

pub struct Request<'a> {
    pub account: &'a str,
    pub ip: IpAddr,
    pub share: &'a str,
}

pub struct State<'a> {
    pub people: &'a [Person],
    /// Accounts allowed on this share by its Samba definition.
    pub members: &'a [String],
    pub allowed: Option<&'a Allowed>,
    pub bans: &'a Bans,
    /// The shared folder is still the owner's own, link-free and safe to
    /// share. A folder replaced by a symlink after sharing would serve its
    /// target.
    pub folder_safe: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Decision {
    pub kind: CheckKind,
    pub device: Option<Device>,
}

impl Decision {
    pub fn admitted(&self) -> bool {
        matches!(self.kind, CheckKind::Opened | CheckKind::Pinned)
    }
}

fn refused(device: Option<Device>) -> Decision {
    Decision {
        kind: CheckKind::Refused,
        device,
    }
}

/// The device behind a neighbour entry. A ZeroTier address must decode to
/// a node on that interface's network, which must have no active bridge;
/// anything else is refused.
pub fn device(neighbour: &Neighbour, allowed: &Allowed) -> Option<Device> {
    match allowed.zerotier.get(&neighbour.interface) {
        Some(network) if allowed.bridged.contains(network) => None,
        Some(network) => zerotier::node(neighbour.mac, *network).map(Device::ZeroTier),
        None => (neighbour.mac[0] & 1 == 0 && neighbour.mac != [0; 6])
            .then_some(Device::Mac(neighbour.mac)),
    }
}

/// Decide, and pin the device on the person's first sign-in. Callers hold
/// the pin lock across the decision and the write.
pub fn decide(
    request: &Request<'_>,
    state: &State<'_>,
    neighbour: Option<&Neighbour>,
    pins: &mut Pins,
) -> Decision {
    let account = request.account.to_ascii_lowercase();
    let (Some(allowed), Some(neighbour)) = (state.allowed, neighbour) else {
        return refused(None);
    };
    let device = device(neighbour, allowed);
    let person = state.people.iter().find(|p| p.account == account);
    let on_network = allowed
        .shares
        .get(&request.share.to_lowercase())
        .is_some_and(|pairs| {
            pairs
                .iter()
                .any(|p| p.interface == neighbour.interface && p.prefix.contains(request.ip))
        });
    let Some(device) = device else {
        return refused(None);
    };
    if !state.folder_safe
        || person.is_none_or(|p| p.disabled || p.pending.is_some())
        || !state.members.contains(&account)
        || !on_network
        || state.bans.is_banned(&device)
        || state.bans.is_banned(&Device::Ip(request.ip))
    {
        return refused(Some(device));
    }
    let list = pins.entry(account).or_default();
    let kind = if list.is_empty() {
        list.push(device);
        CheckKind::Pinned
    } else if list.contains(&device) {
        CheckKind::Opened
    } else {
        CheckKind::NewDevice
    };
    Decision {
        kind,
        device: Some(device),
    }
}

#[cfg(test)]
mod tests;
