//! Pure ZeroTier model types, parsers, metrics, name resolution, and local nickname store.
#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod cache;
pub mod clock;
pub mod mac;
pub mod members;
pub mod metrics;
pub mod names;
pub mod nicknames;
pub mod parse;

pub use metrics::Unavailable as MetricsUnavailable;
pub use names::{MAX_CHARS, Name, Source, Via, accepts, typed};
pub use nicknames::NicknameError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Smb {
    /// The connection completed: file sharing is reachable.
    Open,
    /// Refused: the device is up but is not sharing.
    Closed,
    /// No answer within the timeout: unknown, not offline.
    Silent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reach {
    pub smb: Smb,
    pub rtt_ms: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub reply: Option<Command>,
    pub visible: bool,
    pub health: Health,
    pub error: Option<String>,
    /// A nickname that could not be saved or accepted, for a desktop notification.
    /// Set only on the reply to that command; the row keeps its previous name.
    pub name_failure: Option<String>,
    pub device_id: Option<String>,
    pub networks: Vec<Network>,
    pub read_only: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Health {
    #[default]
    Stopped,
    Starting,
    Stopping,
    Online,
    Offline,
    /// Running, but local status is not available.
    Unknown,
    Failed,
}

impl Health {
    #[inline]
    pub fn running(self) -> bool {
        matches!(
            self,
            Self::Starting | Self::Online | Self::Offline | Self::Unknown
        )
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Network {
    pub id: String,
    pub name: String,
    pub status: String,
    pub connected: bool,
    pub addresses: Vec<String>,
    pub interface: Option<String>,
    /// Resolved virtual IPs observed locally, without any claim of membership.
    /// None when unavailable or superseded by an authorized directory.
    pub neighbors: Option<Vec<String>>,
    /// None means no authorized directory, distinct from an empty one.
    pub devices: Option<Vec<Device>>,
    /// Original directory snapshot time in Unix seconds, independent of panel refresh.
    pub members_updated_at: Option<u64>,
    /// Live member list. Filled only while the user is viewing this network's
    /// members; None otherwise, which is distinct from an empty list.
    pub peers: Option<Peers>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Presence {
    /// No path information: never talked to, or metrics are unavailable.
    #[default]
    Unknown,
    /// At least one live ZeroTier path.
    Online,
    /// Paths exist but none is alive.
    Unreachable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Peer {
    pub id: String,
    pub name: Name,
    /// The name without a nickname, which clearing the nickname restores.
    pub discovered: Name,
    pub addresses: Vec<String>,
    pub presence: Presence,
    /// Mean path latency of recent samples, kept until a newer one arrives.
    pub latency_ms: Option<u32>,
    /// What a connect to file sharing returned, when probing is running.
    pub reach: Option<Reach>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Peers {
    pub list: Vec<Peer>,
    /// False when the service's metrics file is missing or stale.
    pub metrics: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub name_source: Source,
    /// The directory's own name, kept when a nickname replaces `name`.
    pub directory_name: Option<String>,
    pub phone: bool,
    pub online: Option<bool>,
    pub firewall: Option<bool>,
    pub addresses: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Refresh,
    Start,
    Stop,
    Join(String),
    /// Set or clear (`None`, empty or invalid) the local nickname of a device.
    Nickname(String, Option<String>),
    /// What the user is looking at. Sent on change; never answered.
    Watch(Watch),
    /// Allow or forbid contacting other members (SMB connect, name queries).
    /// Off at start; only the approved member-list UI turns it on. Never answered.
    Probing(bool),
}

/// How much the worker may do, from nothing to live member data.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Watch {
    /// Popup closed: no timers, probes or process spawns, only service events.
    #[default]
    Closed,
    /// Popup open on anything but a member list: events only, no timers.
    Open,
    /// Member list of this network: refresh, probe and look up names every 2 s.
    Members(String),
}

#[inline]
pub fn valid_id(id: &str) -> bool {
    stilra_network_api::zerotier::valid_network_id(id)
}
