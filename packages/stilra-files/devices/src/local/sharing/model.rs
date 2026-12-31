use super::{AdminError, Export, edit};
use files_network_ops::network::Location;
use std::path::PathBuf;
use stilra_samba_admin_api::{
    Network,
    attempt::Attempt,
    devices::{Device, Entry, Pins},
    known::KnownDevices,
    pending::Permission,
    people::Person,
    reach::Reachable,
    runtime::Runtime,
    seen::Seen,
    trust::Trusted,
};
use stilra_samba_client::safety::Unsafe;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Action {
    Inspect,
    Apply {
        before: Option<Box<Export>>,
        after: Option<Box<Export>>,
    },
    Create(String, Access),
    Edit {
        original: Usershare,
        name: String,
        /// Keep the original ACL unless a new access mode was explicitly chosen.
        access: Option<Access>,
    },
    Stop(String),
    People(Change),
}

/// One change to people, devices or networks. The helper checks ownership.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Change {
    /// A new person by display name, who views until told otherwise. The
    /// reply carries their password once.
    Add(String),
    /// What a person invited before sharing may do once it is shared.
    Permit(String, Permission),
    Renew(String),
    Enable(String),
    /// Forget an account no share lists any more.
    Forget(String),
    Allow(String, Device),
    Unpin(String, Device),
    Ban(Device),
    Unban(Device),
    Trust(Network, String),
    Untrust(Network),
    /// Start sharing again after it failed to run.
    Retry,
}

/// Who can reach this owner's shares and where, from the owner's view.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct People {
    /// People this owner invited, some still pending for an unshared folder.
    pub people: Vec<Person>,
    pub pins: Pins,
    /// Devices refused as new, until the owner allows or blocks them.
    pub waiting: Pins,
    pub banned: Vec<Entry>,
    /// Local networks this owner marked private.
    pub trusted: Vec<Trusted>,
    /// Announced names and last sightings of pinned and waiting devices.
    pub devices: KnownDevices,
    /// The networks this computer is on; `None` while nothing is shared.
    pub networks: Option<Vec<Reachable>>,
    /// ZeroTier networks joined, read while the guard is down so they can be
    /// chosen before the first share. Empty when unknown.
    pub zerotier_seen: Vec<Seen>,
    /// Whether this owner lists a share, and whether Samba and the guard
    /// really run for it.
    pub shared: bool,
    pub runtime: Runtime,
    /// The latest connection to each of this owner's shares.
    pub attempts: Vec<Attempt>,
}

/// A password shown once, right after it was generated.
#[derive(Clone, Eq, PartialEq)]
pub struct Issued {
    pub account: String,
    pub password: String,
}

impl std::fmt::Debug for Issued {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "Issued({})", self.account)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Status {
    pub host: String,
    pub current: Option<Share>,
    pub owner: String,
    pub accounts: Vec<String>,
    pub managed: bool,
    /// Setup guidance only. The helper verifies the owner on every change.
    pub eligible: bool,
    /// An owner-only traversal barrier. None does not establish access.
    pub blocked_at: Option<PathBuf>,
    /// Why this folder is never shared, checked before any prompt.
    pub refusal: Option<Unsafe>,
    pub people: People,
    pub issued: Option<Issued>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Share {
    Configured(String),
    Managed(Export),
    Usershare(Usershare),
}

impl Share {
    pub fn name(&self) -> &str {
        match self {
            Self::Configured(name) => name,
            Self::Managed(export) => &export.name,
            Self::Usershare(share) => &share.name,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Usershare {
    pub name: String,
    pub origin: Origin,
    pub access: Option<Access>,
    pub comment: String,
    pub acl: String,
    pub guest: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Origin {
    Configured,
    OtherUser,
    Owned,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Access {
    ReadOnly,
    ReadWrite,
}

impl Access {
    pub(super) fn acl(self) -> &'static str {
        match self {
            Self::ReadOnly => "S-1-1-0:R",
            Self::ReadWrite => "S-1-1-0:F",
        }
    }
}

impl Usershare {
    pub fn owned(name: String, access: Access) -> Self {
        Self {
            name,
            origin: Origin::Owned,
            access: Some(access),
            comment: String::new(),
            acl: access.acl().into(),
            guest: "n".into(),
        }
    }

    pub fn can_stop(&self) -> bool {
        self.origin == Origin::Owned && valid_name(&self.name)
    }

    pub fn can_edit(&self) -> bool {
        self.can_stop() && self.guest == "n" && edit::supported(&self.acl)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Setup,
    Admin(AdminError),
    InvalidFolder,
    InvalidName,
    Conflict,
    Changed,
    Managed,
    Unsupported,
    Partial,
    Failed,
}

impl Error {
    pub fn message(self) -> &'static str {
        match self {
            Self::Admin(error) => error.message(),
            Self::Setup => "Enable Samba usershares and check your sharing permissions.",
            Self::InvalidFolder => "Choose a local folder you own.",
            Self::InvalidName => "Choose another name for this share.",
            Self::Conflict => "This share name is already in use.",
            Self::Changed => "Sharing changed. Check this folder again.",
            Self::Managed => "Only the administrator or the owner of this share can change it.",
            Self::Unsupported => {
                "Files can’t preserve this share’s settings. Use Samba to edit it."
            }
            Self::Partial => "The rename couldn’t be confirmed. Check both share names in Samba.",
            Self::Failed => "Samba couldn’t confirm the change. Check sharing again.",
        }
    }
}

pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 80
        && name == name.trim()
        && !name.starts_with(['-', '.'])
        && !name.ends_with(['.', '$'])
        && !["homes", "global", "printers", "ipc", "admin"]
            .iter()
            .any(|reserved| name.eq_ignore_ascii_case(reserved))
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || " ._-()".contains(c))
}

pub fn address(host: &str, name: &str) -> Option<String> {
    Some(Location::smb_share(host, name).ok()?.uri().to_owned())
}
