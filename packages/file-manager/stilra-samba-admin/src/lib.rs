//! Opt-in Samba management. Clients submit one typed change to an installed,
//! policy-authorized helper. They never write the Samba configuration.
#![forbid(unsafe_code)]

mod accounts;
pub mod client_password;
mod config;
mod request;

use std::{
    fs, io,
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
};

use stilra_os::permissions::verified_tool;

pub use accounts::{account, accounts, eligible, eligible_path, owner, target};
pub use config::{Export, decode, encode, valid_name};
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
    let path = verified_tool(Path::new(FILE))?;
    if path != Path::new(FILE) || fs::symlink_metadata(&path)?.is_symlink() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let bytes = stilra_sys::fs::read_regular_limited(&path, config::LIMIT)?;
    decode(&bytes).ok_or_else(|| io::ErrorKind::InvalidData.into())
}

fn command() -> Result<Command, Error> {
    let pkexec = ["/run/wrappers/bin/pkexec", "/usr/bin/pkexec"]
        .into_iter()
        .find_map(|name| verified_tool(Path::new(name)).ok())
        .ok_or(Error::Unavailable)?;
    let mut command = Command::new(pkexec);
    command
        .arg("--disable-internal-agent")
        .arg(installed().map_err(|_| Error::Unavailable)?)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    Ok(command)
}

/// A missing prior export creates a share. A missing replacement stops it.
pub fn apply(before: Option<&Export>, after: Option<&Export>) -> Result<(), Error> {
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
