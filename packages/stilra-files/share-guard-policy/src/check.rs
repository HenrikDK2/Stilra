//! Samba runs this as root before each share connection (`root preexec`,
//! closing on failure). Nothing in the share is readable until it returns
//! success, so a device that is not pinned never gets a window. It also
//! narrows the firewall's union of networks to this share's availability.
use std::net::IpAddr;
use stilra_samba_admin_api::{
    attempt::Reason,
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
    /// Why it did not open, for every kind but `Opened` and `Pinned`.
    pub reason: Option<Reason>,
}

impl Decision {
    #[inline]
    pub fn admitted(&self) -> bool {
        matches!(self.kind, CheckKind::Opened | CheckKind::Pinned)
    }
}

#[inline]
fn refused(device: Option<Device>, reason: Reason) -> Decision {
    Decision {
        kind: CheckKind::Refused,
        device,
        reason: Some(reason),
    }
}

#[inline]
fn ascii_lower(text: &str) -> std::borrow::Cow<'_, str> {
    if text.bytes().any(|b| b.is_ascii_uppercase()) {
        std::borrow::Cow::Owned(text.to_ascii_lowercase())
    } else {
        std::borrow::Cow::Borrowed(text)
    }
}

#[inline]
fn unicode_lower(text: &str) -> std::borrow::Cow<'_, str> {
    if text.chars().any(char::is_uppercase) {
        std::borrow::Cow::Owned(text.to_lowercase())
    } else {
        std::borrow::Cow::Borrowed(text)
    }
}

/// The device behind a neighbour entry. A ZeroTier address must decode to
/// a node on that interface's network, which must have no active bridge;
/// anything else is refused.
#[inline]
pub fn device(neighbour: &Neighbour, allowed: &Allowed) -> Option<Device> {
    match allowed.zerotier.get(&neighbour.interface) {
        Some(network) if allowed.bridged.contains(network) => None,
        Some(network) => zerotier::node(neighbour.mac, *network).map(Device::ZeroTier),
        None => (neighbour.mac[0] & 1 == 0 && neighbour.mac != [0; 6])
            .then_some(Device::Mac(neighbour.mac)),
    }
}

struct StackStr {
    buf: [u8; 64],
    len: usize,
}

impl std::fmt::Write for StackStr {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        let bytes = text.as_bytes();
        if self.len + bytes.len() > self.buf.len() {
            return Err(std::fmt::Error);
        }

        self.buf[self.len..self.len + bytes.len()].copy_from_slice(bytes);
        self.len += bytes.len();
        Ok(())
    }
}

#[inline]
fn is_banned(bans: &Bans, device: Device) -> bool {
    use std::fmt::Write as _;
    if bans.banned.is_empty() {
        return false;
    }

    let mut stack = StackStr {
        buf: [0; 64],
        len: 0,
    };
    if write!(stack, "{device}").is_ok() {
        let key = &stack.buf[..stack.len];
        bans.banned.iter().any(|e| e.key.as_bytes() == key)
    } else {
        bans.is_banned(&device)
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
    let Some(allowed) = state.allowed else {
        return refused(None, Reason::State);
    };
    let Some(neighbour) = neighbour else {
        return refused(None, Reason::Neighbour);
    };
    let Some(device) = device(neighbour, allowed) else {
        return refused(None, Reason::DeviceId);
    };

    let account = ascii_lower(request.account);
    let person = state.people.iter().find(|p| p.account == account.as_ref());
    let share = unicode_lower(request.share);
    let on_network = allowed.shares.get(share.as_ref()).is_some_and(|pairs| {
        pairs
            .iter()
            .any(|p| p.interface == neighbour.interface && p.prefix.contains(request.ip))
    });
    let why = if !state.folder_safe {
        Some(Reason::Folder)
    } else if person.is_none() {
        Some(Reason::UnknownUser)
    } else if person.is_some_and(|p| p.disabled || p.pending.is_some()) {
        Some(Reason::AccountOff)
    } else if !state.members.iter().any(|m| m == account.as_ref()) {
        Some(Reason::NotMember)
    } else if !on_network {
        Some(Reason::WrongNetwork)
    } else if is_banned(state.bans, device) || is_banned(state.bans, Device::Ip(request.ip)) {
        Some(Reason::Banned)
    } else {
        None
    };
    if let Some(reason) = why {
        return refused(Some(device), reason);
    }

    let kind = if let Some(list) = pins.get_mut(account.as_ref()) {
        if list.is_empty() {
            list.push(device);
            CheckKind::Pinned
        } else if list.contains(&device) {
            CheckKind::Opened
        } else {
            CheckKind::NewDevice
        }
    } else {
        pins.insert(account.into_owned(), vec![device]);
        CheckKind::Pinned
    };
    Decision {
        kind,
        device: Some(device),
        reason: (kind == CheckKind::NewDevice).then_some(Reason::DeviceWaiting),
    }
}

#[cfg(test)]
mod tests;
