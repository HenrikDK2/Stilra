//! Samba sharing records, wire formats and validation shared by the client and helper.
#![forbid(unsafe_code)]

pub mod attempt;
mod config;
pub mod devices;
pub mod fingerprint;
pub mod known;
pub mod network;
pub mod pending;
pub mod people;
pub mod reach;
pub mod runtime;
pub mod seen;
pub mod trust;

pub use config::{
    CHECK, Export, LIMIT as MAX_EXPORT_BYTES, VETO, decode, encode, login, safe_path, valid_name,
};
pub use network::{Availability, Network};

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
    /// The folder did not pass the sharing safety checks.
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
