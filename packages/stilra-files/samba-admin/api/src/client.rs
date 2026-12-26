//! Files' side of people, devices and networks. Reads come from the caller's
//! own view without a prompt; changes go through the polkit helper.
//! Restricting changes need no administrator.
use std::{io::Read, path::Path, process::Stdio};

use super::{
    Error, Network, command,
    devices::{Device, Entry, Pins},
    people::{Permission, Person},
    result,
    seen::{self, Seen},
    view::{self, View},
};
use stilra_sys::{inherit, peercred::effective_uid};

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

/// The ZeroTier networks this computer has joined, from the read-only
/// `inspect` operation (no administrator prompt). Empty when unknown.
pub fn zerotier_seen() -> Result<Vec<Seen>, Error> {
    let mut command = command()?;
    command.arg("inspect").stdout(Stdio::piped());
    inherit::new_session(&mut command);
    let mut child = command.spawn().map_err(|_| Error::Failed)?;
    let mut bytes = Vec::new();
    let read = child
        .stdout
        .take()
        .ok_or(Error::Failed)?
        .take(seen::LIMIT as u64 + 1)
        .read_to_end(&mut bytes);
    let status = child.wait().map_err(|_| Error::Failed)?;
    read.map_err(|_| Error::Failed)?;
    result(status)?;
    Ok(seen::decode(&bytes))
}

/// A new share-only account for `name`, invited for `folder`: its account
/// name and password. Show the password once; Stilra keeps no copy. The
/// person is `pending` and cannot sign in until a share of `folder` (or any
/// other share) lists them. A share of `folder` gives them `permission`.
pub fn add_person(
    name: &str,
    folder: &Path,
    permission: Permission,
) -> Result<(String, String), Error> {
    let folder = folder.to_str().ok_or(Error::Invalid)?;
    match capture(&["add", name, folder, permission.text()])?.as_slice() {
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

/// Change what a pending person gets once their folder is shared. Active
/// people's permission is their share's readers and writers.
pub fn set_pending_permission(account: &str, permission: Permission) -> Result<(), Error> {
    run(&["permit", account, permission.text()])
}

/// Lift a lockout or a disable after a ban.
pub fn enable_person(account: &str) -> Result<(), Error> {
    run(&["enable", account])
}

/// Only for a person no share lists any more.
pub fn remove_person(account: &str) -> Result<(), Error> {
    run(&["restrict", "remove", account])
}

/// End the caller's shares at `path` and below it, before the folder goes.
/// People who had nothing else are removed. `path` has no links in it.
pub fn withdraw(path: &Path) -> Result<(), Error> {
    let text = path.to_str().ok_or(Error::Invalid)?;
    run(&["restrict", "withdraw", text])
}

/// End the caller's shares whose folder is gone. Their people stay invited
/// nowhere, but keep their account.
pub fn prune() -> Result<(), Error> {
    run(&["restrict", "prune"])
}

pub fn trust_network(network: &Network, name: &str) -> Result<(), Error> {
    run(&["trust", &network.to_string(), name])
}

pub fn forget_network(network: &Network) -> Result<(), Error> {
    run(&["restrict", "untrust", &network.to_string()])
}

/// Start sharing again: confirm people, start Samba and the guard, verify.
pub fn retry_sharing() -> Result<(), Error> {
    run(&["retry"])
}

/// Allow: add a device to a person's pinned devices.
pub fn allow_device(account: &str, device: Device) -> Result<(), Error> {
    run(&["pin", account, &device.to_string()])
}

pub fn remove_device(account: &str, device: Device) -> Result<(), Error> {
    run(&["restrict", "unpin", account, &device.to_string()])
}

/// Block: ban a device on every share. No password, but only for a device
/// pinned or waiting for one of the caller's people (else `Denied`).
pub fn ban_device(device: Device) -> Result<(), Error> {
    run(&["restrict", "ban", &device.to_string()])
}

pub fn unban_device(device: Device) -> Result<(), Error> {
    run(&["unban", &device.to_string()])
}

/// Everything the calling user may read in one go.
pub fn view() -> Result<View, Error> {
    view::read(effective_uid()).map_err(|_| Error::Unavailable)
}

/// The people the calling user invited.
pub fn people() -> Result<Vec<Person>, Error> {
    Ok(view()?.people)
}

/// Bans of the caller's devices and bans that protect every owner.
pub fn bans() -> Result<Vec<Entry>, Error> {
    Ok(view()?.banned)
}

pub fn pins() -> Result<Pins, Error> {
    Ok(view()?.pins)
}

/// Devices refused as new, per person, until Allow or Block.
pub fn waiting() -> Result<Pins, Error> {
    Ok(view()?.waiting)
}
