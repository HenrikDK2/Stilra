//! Trusted networks, pinned devices and bans. Granting access needs an
//! administrator; `restrict` operations only take access away.
use std::{collections::BTreeSet, path::Path};
use stilra_os_api::AtomicWrite;
use stilra_samba_admin::{
    Error, Network, attempt,
    devices::{self, Bans, Device, Pins},
    trust::{self, Trusted},
};

fn read(path: &Path) -> Result<Vec<u8>, Error> {
    match stilra_sys::fs::read_regular_limited(path, 1024 * 1024) {
        Ok(bytes) => Ok(bytes),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(_) => Err(Error::Unavailable),
    }
}

/// Root-only; owners read their part through their view.
fn write(path: &Path, text: Option<String>) -> Result<(), Error> {
    AtomicWrite::private(path)
        .write(text.ok_or(Error::Invalid)?.as_bytes())
        .map_err(|_| Error::Failed)
}

/// Samba's connection check pins first devices under the same lock.
fn with_pins<T>(change: impl FnOnce(&mut Pins) -> Result<T, Error>) -> Result<T, Error> {
    let _lock = devices::lock().map_err(|_| Error::Unavailable)?;
    let path = Path::new(devices::PINS);
    let mut pins = devices::decode_pins(&read(path)?).ok_or(Error::Unavailable)?;
    let value = change(&mut pins)?;
    write(path, devices::encode_pins(&pins))?;
    Ok(value)
}

/// Allow or Block answers a waiting device for `accounts` (`None`: all).
/// With `own`, the device must be pinned or waiting for one of them.
fn settle(accounts: Option<&[String]>, device: Device, own: bool) -> Result<(), Error> {
    let _lock = devices::lock().map_err(|_| Error::Unavailable)?;
    let pins = devices::decode_pins(&read(Path::new(devices::PINS))?).ok_or(Error::Unavailable)?;
    settle_in(Path::new(devices::WAITING), &pins, accounts, device, own)
}

fn settle_in(
    path: &Path,
    pins: &Pins,
    accounts: Option<&[String]>,
    device: Device,
    own: bool,
) -> Result<(), Error> {
    let mut waiting = devices::decode_pins(&read(path)?).ok_or(Error::Unavailable)?;
    answer(pins, &mut waiting, accounts, device, own)?;
    write(path, devices::encode_pins(&waiting))
}

fn answer(
    pins: &Pins,
    waiting: &mut Pins,
    accounts: Option<&[String]>,
    device: Device,
    own: bool,
) -> Result<(), Error> {
    let chosen = |name: &String| accounts.is_none_or(|list| list.contains(name));
    let known = pins
        .iter()
        .chain(waiting.iter())
        .any(|(name, list)| chosen(name) && list.contains(&device));
    if own && !known {
        return Err(Error::Denied);
    }
    for (name, list) in waiting.iter_mut() {
        if chosen(name) {
            list.retain(|d| *d != device);
        }
    }
    waiting.retain(|_, list| !list.is_empty());
    Ok(())
}

/// The caller's own people.
fn accounts(owner: u32) -> Result<Vec<String>, Error> {
    let people = stilra_samba_admin::people().map_err(|_| Error::Unavailable)?;
    Ok(people
        .into_iter()
        .filter(|p| p.owner == owner)
        .map(|p| p.account)
        .collect())
}

fn ban(owner: u32, found: Device) -> Result<(), Error> {
    let key = found.to_string();
    let now = devices::now();
    with_bans(|bans| {
        if !bans
            .banned
            .iter()
            .any(|e| e.key == key && e.owner == Some(owner))
        {
            bans.banned.push(devices::Entry {
                key,
                reason: devices::Reason::Owner,
                at: now,
                owner: Some(owner),
            });
        }
    })
}

fn with_bans(change: impl FnOnce(&mut Bans)) -> Result<(), Error> {
    let path = Path::new(devices::BANS);
    let mut bans = Bans::decode(&read(path)?).ok_or(Error::Unavailable)?;
    change(&mut bans);
    write(path, bans.encode())?;
    crate::units::refresh_guard()
}

fn owns(owner: u32, account: &str) -> Result<(), Error> {
    let people = stilra_samba_admin::people().map_err(|_| Error::Unavailable)?;
    people
        .iter()
        .any(|p| p.account == account && p.owner == owner)
        .then_some(())
        .ok_or(Error::Denied)
}

fn device(text: &str) -> Result<Device, Error> {
    Device::parse(text).ok_or(Error::Invalid)
}

/// Remove the bans on `device` that `owner` may see.
fn lift(bans: &mut Bans, device: Device, owner: u32) {
    let key = device.to_string();
    bans.banned.retain(|e| e.key != key || !e.visible_to(owner));
}

/// Unreadable trust is never overwritten: rewriting it would lose every
/// entry. A missing file is an empty list.
fn load(bytes: &[u8]) -> Result<Vec<Trusted>, Error> {
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    trust::decode(bytes).ok_or(Error::Unavailable)
}

fn with_trust(owner: u32, change: impl FnOnce(&mut Vec<Trusted>)) -> Result<(), Error> {
    let path = trust::path(owner);
    let mut list = load(&read(&path)?)?;
    change(&mut list);
    write(&path, trust::encode(&list))?;
    crate::units::refresh_guard()
}

/// Operations that need administrator approval.
pub(super) fn grant(owner: u32, operation: &str, args: &[String]) -> Result<(), Error> {
    match (operation, args) {
        ("trust", [network, name]) => {
            let network = Network::parse(network)
                .filter(Network::local)
                .ok_or(Error::Invalid)?;
            // Only the network this computer is on: the guard pins whatever
            // it first sees under the entry.
            // The entry is bound to that active connection: the guard records
            // only on it, so a later lookalike connection is never pinned.
            let connection = crate::current::permit(&network, &crate::current::read())?;
            let name = name.clone();
            let at = devices::now();
            with_trust(owner, |list| {
                list.retain(|t| t.network != network);
                list.push(Trusted::on(network, name, connection, at));
            })
        }
        ("pin", [account, text]) => {
            owns(owner, account)?;
            let found = device(text)
                .ok()
                .filter(|d| d.pinnable())
                .ok_or(Error::Invalid)?;
            let waiting = devices::decode_pins(&read(Path::new(devices::WAITING))?)
                .ok_or(Error::Unavailable)?;
            if !devices::waits(&waiting, account, found) {
                return Err(Error::Denied);
            }
            with_pins(|pins| {
                let list = pins.entry(account.clone()).or_default();
                if !list.contains(&found) {
                    list.push(found);
                }
                Ok(())
            })?;
            settle(Some(std::slice::from_ref(account)), found, false)?;
            // Allow answers every earlier block; the guard clears the rest.
            with_bans(|bans| lift(bans, found, owner))
        }
        // Any device, such as one that never tried to sign in.
        ("ban", [text]) => {
            let found = device(text)?;
            if found.pinnable() {
                settle(None, found, false)?;
            }
            ban(owner, found)
        }
        ("unban", [text]) => {
            let found = device(text)?;
            with_bans(|bans| lift(bans, found, owner))
        }
        _ => Err(Error::Invalid),
    }
}

/// `restrict OPERATION …`: allowed for the active session's own shares.
pub(super) fn restrict(owner: u32, args: &[String]) -> Result<(), Error> {
    match args {
        [op, network] if op == "untrust" => {
            let network = Network::parse(network).ok_or(Error::Invalid)?;
            with_trust(owner, |list| list.retain(|t| t.network != network))
        }
        [op, account, text] if op == "unpin" => {
            owns(owner, account)?;
            let found = device(text)?;
            with_pins(|pins| {
                if let Some(list) = pins.get_mut(account) {
                    list.retain(|d| *d != found);
                }
                pins.retain(|_, list| !list.is_empty());
                Ok(())
            })
        }
        // Without a password: only a device that tried one of the caller's
        // own people.
        [op, text] if op == "ban" => {
            let found = device(text)?;
            settle(Some(&accounts(owner)?), found, true)?;
            ban(owner, found)
        }
        [op, account] if op == "remove" => crate::person::remove(owner, account),
        _ => Err(Error::Invalid),
    }
}

/// Forget a removed person's devices, pinned and waiting.
pub(super) fn forget(account: &str) -> Result<(), Error> {
    let _lock = devices::lock().map_err(|_| Error::Unavailable)?;
    for path in [devices::PINS, devices::WAITING] {
        forget_in(Path::new(path), account)?;
    }
    Ok(())
}

fn forget_in(path: &Path, account: &str) -> Result<(), Error> {
    let mut pins = devices::decode_pins(&read(path)?).ok_or(Error::Unavailable)?;
    if pins.remove(account).is_none() {
        return Ok(());
    }
    write(path, devices::encode_pins(&pins))
}

/// Drop recorded attempts on shares `owner` no longer has. `shares` are
/// lowercase, like the names in the file.
pub(super) fn keep_attempts(owner: u32, shares: &[String]) -> Result<(), Error> {
    let _lock = devices::lock().map_err(|_| Error::Unavailable)?;
    keep_attempts_in(Path::new(attempt::ATTEMPTS), owner, shares)
}

fn keep_attempts_in(path: &Path, owner: u32, shares: &[String]) -> Result<(), Error> {
    let bytes = read(path)?;
    if bytes.is_empty() {
        return Ok(());
    }
    let shares: BTreeSet<_> = shares.iter().collect();
    // Only shown, never decided on: an unreadable list starts empty.
    let old = attempt::decode(&bytes);
    let mut list = old.clone().unwrap_or_default();
    list.retain(|a| a.owner != owner || a.share.is_empty() || shares.contains(&a.share));
    if old.as_ref() == Some(&list) {
        return Ok(());
    }
    write(path, Some(attempt::encode(&list)))
}

#[cfg(test)]
mod tests;
