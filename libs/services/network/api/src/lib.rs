//! Network identities, link transitions and NetworkManager endpoint names.
#![forbid(unsafe_code)]

mod active;
mod identity;
mod links;
pub use active::{ActiveConnection, ActiveNetworks, Gateway, Kind, WifiAccess};
pub use identity::{Identity, Mac, Ssid};
pub use links::{Connectivity, Link, LinkEvent};
mod prefix;
pub use prefix::Prefix;
pub mod zerotier;
pub const NM: &str = "org.freedesktop.NetworkManager";
pub const ROOT: &str = "/org/freedesktop/NetworkManager";
pub const ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";
pub const PROFILE: &str = "org.freedesktop.NetworkManager.Settings.Connection";
