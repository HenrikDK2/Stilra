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

/// Whether `name` is a safe Linux interface name (1..16 bytes, ASCII alnum/`-`/`_`/`.`,
/// excluding `.` and `..` so it is safe to join onto `/sys/class/net`).
#[inline]
pub fn valid_interface(name: &str) -> bool {
    (1..16).contains(&name.len())
        && name != "."
        && name != ".."
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}
