//! Local ZeroTier service control. The local client cannot enumerate network members.
mod local;
mod members;
mod neighbors;
mod parse;
#[cfg(test)]
mod tests;
mod worker;

pub use worker::watch;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub reply: Option<Command>,
    pub visible: bool,
    pub health: Health,
    pub error: Option<String>,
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
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub name: String,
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
}

pub fn valid_id(id: &str) -> bool {
    id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit())
}
