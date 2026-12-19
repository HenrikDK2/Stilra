//! Xwayland window-manager state owned by the compositor root and by each surface.

use super::{FocusDelivery, Keys, RoutedKey};

/// Compositor-wide Xwayland bookkeeping (`State.x`).
#[derive(Default)]
pub struct XState {
    pub focus: FocusDelivery,
    pub events: Vec<RoutedKey>,
    pub keys: Keys,
    /// Non-primary buttons (bit = code - 274) pressed over a native window and sent to Xwayland.
    pub buttons: u8,
    /// Keys pressed over a native window and forwarded to Xwayland via `--xwayland-keys all`.
    pub passed_keys: [u64; 12],
    pub close: Vec<u32>,
    pub windows_changed: bool,
}

/// X11 window facts of one surface (`Surface.x`).
#[derive(Default)]
pub struct XSurface {
    pub window: Option<u32>,
    pub pressed: [u64; 4],
    pub override_redirect: bool,
    pub owner: u32,
    pub pid: u32,
    pub floating: bool,
    /// Preferred content size in physical pixels for managed X dialogs.
    pub preferred: Option<(i32, i32)>,
    /// X11 transients have no desktop model entry.
    pub transient_minimized: bool,
    pub client: Option<wayland_server::backend::ClientId>,
    pub serial: Option<u64>,
    /// `_GTK_FRAME_EXTENTS` of the X11 window (left, right, top, bottom, X units).
    pub extents: Option<[i32; 4]>,
}
