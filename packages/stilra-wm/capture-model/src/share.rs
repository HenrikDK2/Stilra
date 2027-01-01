//! What wm keeps for the screen sharing portal: its connections and settings, the picker
//! feed and global shortcuts. The behaviour is `stilra-wm`'s `capture/share.rs`.

pub mod picker;
pub mod session_end;
pub mod shortcuts;

use stilra_protocols::server::share::wm_share_v1::WmShareV1;
use wm_settings::config::ShareSettings;

/// Portal-facing share state.
#[derive(Default)]
pub struct Share {
    pub binds: Vec<WmShareV1>,
    pub picker: picker::Pickers,
    /// Scope requests of start commands spawned before the portal sent `ready`.
    pub pending_scopes: Vec<(u32, String)>,
    /// Output refresh in mHz, for picker output events.
    pub refresh_mhz: u32,
    /// `screenshare` stream settings; sent to the portal at bind and on change.
    pub settings: ShareSettings,
    /// GlobalShortcuts triggers of the portal.
    pub shortcuts: shortcuts::Shortcuts,
}

pub const MAX_PORTAL_INHIBITS: usize = 128;

pub fn set_portal_inhibit<K: Eq + std::hash::Hash>(
    inhibits: &mut std::collections::HashSet<K>,
    key: K,
    enabled: bool,
) -> bool {
    if enabled {
        inhibits.len() < MAX_PORTAL_INHIBITS && inhibits.insert(key)
    } else {
        inhibits.remove(&key)
    }
}
