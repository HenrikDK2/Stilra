//! Files' side of people, devices and networks. Reads are direct; changes go
//! through the polkit helper. Restricting changes need no administrator.
use std::{io::Read, path::Path, process::Stdio};

use super::{
    Error, Network, command,
    devices::{self, Bans, Device, Pins},
    result,
    trust::{self, Trusted},
};
use stilra_sys::inherit;

fn run(args: &[&str]) -> Result<(), Error> {
    let mut command = command()?;
    command.args(args);
    inherit::new_session(&mut command);
    result(command.status().map_err(|_| Error::Failed)?)
}

/// Run and read up to two short lines from the helper's stdout pipe.
fn capture(args: &[&str]) -> Result<Vec<String>, Error> {
    let mut command = command()?;
    command.args(args).stdout(Stdio::piped());
    inherit::new_session(&mut command);
    let mut child = command.spawn().map_err(|_| Error::Failed)?;
    let mut text = String::new();
    child
        .stdout
        .take()
        .ok_or(Error::Failed)?
        .take(512)
        .read_to_string(&mut text)
        .map_err(|_| Error::Failed)?;
    result(child.wait().map_err(|_| Error::Failed)?)?;
    Ok(text.lines().map(str::to_owned).collect())
}

/// A new share-only account for `name`: its account name and password.
/// Show the password once; Stilra keeps no copy.
pub fn add_person(name: &str) -> Result<(String, String), Error> {
    match capture(&["add", name])?.as_slice() {
        [account, password] => Ok((account.clone(), password.clone())),
        _ => Err(Error::Failed),
    }
}

pub fn new_password(account: &str) -> Result<String, Error> {
    match capture(&["renew", account])?.as_slice() {
        [password] => Ok(password.clone()),
        _ => Err(Error::Failed),
    }
}

/// Lift a lockout or a disable after a ban.
pub fn enable_person(account: &str) -> Result<(), Error> {
    run(&["enable", account])
}

/// Only for a person no share lists any more.
pub fn remove_person(account: &str) -> Result<(), Error> {
    run(&["restrict", "remove", account])
}

pub fn trust_network(network: &Network, name: &str) -> Result<(), Error> {
    run(&["trust", &network.to_string(), name])
}

pub fn forget_network(network: &Network) -> Result<(), Error> {
    run(&["restrict", "untrust", &network.to_string()])
}

/// Allow: add a device to a person's pinned devices.
pub fn allow_device(account: &str, device: Device) -> Result<(), Error> {
    run(&["pin", account, &device.to_string()])
}

pub fn remove_device(account: &str, device: Device) -> Result<(), Error> {
    run(&["restrict", "unpin", account, &device.to_string()])
}

/// Block: ban a device on every share.
pub fn ban_device(device: Device) -> Result<(), Error> {
    run(&["restrict", "ban", &device.to_string()])
}

pub fn unban_device(device: Device) -> Result<(), Error> {
    run(&["unban", &device.to_string()])
}

fn read(path: &Path) -> Result<Vec<u8>, Error> {
    match stilra_sys::fs::read_regular_limited(path, 1024 * 1024) {
        Ok(bytes) => Ok(bytes),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(_) => Err(Error::Unavailable),
    }
}

pub fn bans() -> Result<Bans, Error> {
    Bans::decode(&read(Path::new(devices::BANS))?).ok_or(Error::Unavailable)
}

pub fn pins() -> Result<Pins, Error> {
    devices::decode_pins(&read(Path::new(devices::PINS))?).ok_or(Error::Unavailable)
}

/// Devices refused as new, per person, until Allow or Block.
pub fn waiting() -> Result<Pins, Error> {
    devices::decode_pins(&read(Path::new(devices::WAITING))?).ok_or(Error::Unavailable)
}

pub fn trusted_networks(owner: u32) -> Result<Vec<Trusted>, Error> {
    Ok(trust::decode(&read(&trust::path(owner))?).unwrap_or_default())
}
