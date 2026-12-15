//! Trusted networks, pinned devices and bans. Granting access needs an
//! administrator; `restrict` operations only take access away.
use std::{fs::OpenOptions, os::unix::fs::OpenOptionsExt, path::Path};
use stilra_os::AtomicWrite;
use stilra_samba_admin::{
    Error, Network,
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
    let lock = OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(Path::new(devices::PINS).with_file_name("lock"))
        .map_err(|_| Error::Unavailable)?;
    lock.lock().map_err(|_| Error::Unavailable)?;
    let path = Path::new(devices::PINS);
    let mut pins = devices::decode_pins(&read(path)?).ok_or(Error::Unavailable)?;
    let value = change(&mut pins)?;
    write(path, devices::encode_pins(&pins))?;
    Ok(value)
}

/// Allow or Block answers a waiting device.
fn settle(account: Option<&str>, device: Device) -> Result<(), Error> {
    let lock = OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(Path::new(devices::PINS).with_file_name("lock"))
        .map_err(|_| Error::Unavailable)?;
    lock.lock().map_err(|_| Error::Unavailable)?;
    let path = Path::new(devices::WAITING);
    let mut waiting = devices::decode_pins(&read(path)?).unwrap_or_default();
    for (name, list) in waiting.iter_mut() {
        if account.is_none_or(|a| a == name) {
            list.retain(|d| *d != device);
        }
    }
    waiting.retain(|_, list| !list.is_empty());
    write(path, devices::encode_pins(&waiting))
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

fn with_trust(owner: u32, change: impl FnOnce(&mut Vec<Trusted>)) -> Result<(), Error> {
    let path = trust::path(owner);
    let mut list = trust::decode(&read(&path)?).unwrap_or_default();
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
            let name = name.clone();
            with_trust(owner, |list| {
                list.retain(|t| t.network != network);
                list.push(Trusted { network, name });
            })
        }
        ("pin", [account, text]) => {
            owns(owner, account)?;
            let found = device(text)
                .ok()
                .filter(|d| d.pinnable())
                .ok_or(Error::Invalid)?;
            with_pins(|pins| {
                let list = pins.entry(account.clone()).or_default();
                if !list.contains(&found) {
                    list.push(found);
                }
                Ok(())
            })?;
            settle(Some(account), found)
        }
        ("unban", [text]) => {
            let key = device(text)?.to_string();
            with_bans(|bans| bans.banned.retain(|e| e.key != key || !e.visible_to(owner)))
        }
        _ => Err(Error::Invalid),
    }
}

/// `restrict OPERATION …`: allowed for the active session's own shares.
pub(super) fn restrict(owner: u32, args: &[String]) -> Result<(), Error> {
    let now = stilra_samba_admin::devices::now();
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
        [op, text] if op == "ban" => {
            let found = device(text)?;
            if found.pinnable() {
                settle(None, found)?;
            }
            let key = found.to_string();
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
        [op, account] if op == "remove" => crate::person::remove(owner, account),
        _ => Err(Error::Invalid),
    }
}

/// Forget a removed person's devices.
pub(super) fn forget(account: &str) -> Result<(), Error> {
    with_pins(|pins| {
        pins.remove(account);
        Ok(())
    })
}
