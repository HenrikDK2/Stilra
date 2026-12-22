//! Opt-in Samba management. Clients submit one typed change to an installed,
//! policy-authorized helper. They never write the Samba configuration.
#![forbid(unsafe_code)]

mod accounts;
pub mod attempt;
pub mod client;
mod config;
pub mod devices;
pub mod fingerprint;
pub mod folder;
pub mod known;
pub mod local_api;
pub mod network;
pub mod pending;
pub mod people;
pub mod reach;
mod request;
pub mod runtime;
pub mod safety;
pub mod seen;
pub mod trust;
pub mod view;

use std::{
    fs, io,
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
};

use stilra_os::permissions::{pkexec, verified_tool};

pub use accounts::{account, accounts, eligible, eligible_path, owner, target, uid_of};
pub use config::{CHECK, Export, VETO, decode, encode, valid_name};
pub use network::{Availability, Network};
pub use request::Change;

pub const DIRECTORY: &str = "/var/lib/stilra-samba";
pub const FILE: &str = "/var/lib/stilra-samba/shares.conf";
pub const USERS: &str = "/etc/stilra/samba-users.json";
pub const HELPER: &str = "/etc/stilra/samba-admin";
pub const STATIC: &str = "/etc/stilra/samba-static.json";
pub const CONFIG: &str = "/etc/samba/smb.conf";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Unavailable,
    Denied,
    Changed,
    Conflict,
    Invalid,
    Failed,
    /// See [`safety::check`] for the reason.
    Unsafe,
    /// The network to trust is not the one this computer is connected to.
    NotConnected,
}

impl Error {
    pub fn message(self) -> &'static str {
        match self {
            Self::Unavailable => "Enable Samba management in the system configuration.",
            Self::Denied => "Administrator approval is required for this change.",
            Self::Changed => "The folder or sharing settings changed. Check them again.",
            Self::Conflict => "A share already uses this folder or name.",
            Self::Invalid => "Check the folder, share name and local accounts.",
            Self::Failed => "Samba couldn’t confirm the change. Check sharing again.",
            Self::Unsafe => "This folder can’t be shared.",
            Self::NotConnected => "Connect to this network first, then mark it private.",
        }
    }

    pub fn code(self) -> u8 {
        match self {
            Self::Unavailable => 2,
            Self::Denied => 3,
            Self::Changed => 4,
            Self::Conflict => 5,
            Self::Invalid => 6,
            Self::Failed => 7,
            Self::Unsafe => 8,
            Self::NotConnected => 9,
        }
    }
}

pub fn result(status: ExitStatus) -> Result<(), Error> {
    match status.code() {
        Some(0) => Ok(()),
        Some(2) => Err(Error::Unavailable),
        Some(3 | 126 | 127) => Err(Error::Denied),
        Some(4) => Err(Error::Changed),
        Some(5) => Err(Error::Conflict),
        Some(6) => Err(Error::Invalid),
        Some(8) => Err(Error::Unsafe),
        Some(9) => Err(Error::NotConnected),
        _ => Err(Error::Failed),
    }
}

pub fn installed() -> io::Result<PathBuf> {
    verified_tool(Path::new(HELPER))?.canonicalize()
}

pub fn enabled() -> bool {
    installed().is_ok()
        && [STATIC, USERS]
            .iter()
            .all(|file| verified_tool(Path::new(file)).is_ok())
}

pub fn exports() -> io::Result<Vec<Export>> {
    let bytes = root_file(FILE, config::LIMIT)?;
    decode(&bytes).ok_or_else(|| io::ErrorKind::InvalidData.into())
}

/// Every share with the folder it was made for.
pub fn records() -> io::Result<Vec<folder::Record>> {
    // In this order: a share is listed after its folder is recorded.
    let exports = exports()?;
    Ok(folder::list::join(exports, &folder::list::read()?))
}

fn root_file(path: &str, limit: u64) -> io::Result<Vec<u8>> {
    let trusted = verified_tool(Path::new(path))?;
    if trusted != Path::new(path) || fs::symlink_metadata(&trusted)?.is_symlink() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    stilra_sys::fs::read_regular_limited(&trusted, limit)
}

/// Root only: everyone invited by any owner. A missing file means nobody
/// yet. Owners read their own people through [`client::people`].
pub fn people() -> io::Result<Vec<people::Person>> {
    match root_file(people::PEOPLE, 1024 * 1024) {
        Ok(bytes) => people::decode(&bytes).ok_or_else(|| io::ErrorKind::InvalidData.into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}

fn command() -> Result<Command, Error> {
    let mut command = pkexec().ok_or(Error::Unavailable)?;
    command
        .arg(installed().map_err(|_| Error::Unavailable)?)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    Ok(command)
}

/// A missing prior export creates a share. A missing replacement stops it.
/// Pending people `after` lists for their folder get their chosen
/// permission, whichever list they are in.
pub fn apply(before: Option<&Export>, after: Option<&Export>) -> Result<(), Error> {
    let mut after = after.cloned();
    if let Some(after) = &mut after {
        let uid = stilra_sys::peercred::effective_uid();
        let people = view::read(uid).map(|v| v.people).unwrap_or_default();
        pending::place(after, &people);
    }
    let after = after.as_ref();
    let change = Change::new(before.cloned(), after.cloned())?;
    let status = command()?
        .args(change.arguments()?)
        .status()
        .map_err(|_| Error::Failed)?;
    result(status)?;
    let rows = exports().map_err(|_| Error::Failed)?;
    if rows.iter().find(|row| row.path == change.path()) != after {
        return Err(Error::Changed);
    }
    Ok(())
}
