//! What the shell protocols say about a surface: window, layer and drag icon. No `State`.

use crate::layer_layout::LayerLayout;
use wayland_protocols::xdg::shell::server::xdg_toplevel::XdgToplevel;
use wayland_protocols_wlr::layer_shell::v1::server::zwlr_layer_surface_v1::ZwlrLayerSurfaceV1;
use wm_core_api::{floating::Limits, layout::Rect};

/// How a toplevel asked to open, before its first buffer. The desktop owns it once the window maps.
#[derive(Default, PartialEq, Eq)]
pub enum Opening {
    #[default]
    Windowed,
    Fullscreen,
}

/// The toplevel's `xdg_dialog_v1`, if it has one.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Dialog {
    #[default]
    None,
    Plain,
    /// Blocks its parent.
    Modal,
}

/// A window, native or X11: its identity and what it asked for.
#[derive(Default)]
pub struct WindowRole {
    pub toplevel: Option<XdgToplevel>,
    /// Fullscreen asked for before the first buffer; the desktop owns it once the window maps.
    pub opening: Opening,
    pub app_id: Option<String>,
    /// `xdg_toplevel_tag_v1` tag; app rules labeled `tag:<name>` match it.
    pub tag: Option<String>,
    pub title: String,
    /// Physical pixels at the surface's scale.
    pub limits: Limits,
    /// As the client sent them, in logical pixels; X11 limits are physical in both.
    pub pending_limits: Limits,
    pub parent_id: Option<u32>,
    pub dialog: Dialog,
    pub initial_float: Option<bool>,
    pub ever_floated: bool,
    pub prefer_size: bool,
    pub anchor_buffer: (bool, bool),
    pub resize_serial: Option<u32>,
    /// Last keyboard focus for share restoration. Zero until first focus.
    pub focus_serial: u32,
    pub pass_combos: Vec<wm_settings::config::Combo>,
}

/// Layer-shell role: panels, wallpapers, launchers and notifications.
#[derive(Default)]
pub struct LayerRole {
    pub role: Option<ZwlrLayerSurfaceV1>,
    /// Empty for other roles.
    pub namespace: String,
    pub initial_stack: i8,
    pub layout: LayerLayout,
    pub pending_layout: LayerLayout,
    pub bounds: Rect,
    /// Output id the surface sits on; 0 for other roles.
    pub output: u32,
}

/// Drag-and-drop icon role.
#[derive(Default)]
pub struct DragIcon {
    pub role: bool,
    pub offset: (i32, i32),
    pub pending_offset: Option<(i32, i32)>,
}

/// Where a surface is in the drawing order.
#[derive(Default)]
pub struct StackOrder {
    /// Background -2, bottom -1, windows 0, top 1, overlay 2.
    pub layer: i8,
    /// The floating window whose stack this one is in; `None` for tiles.
    pub root: Option<u32>,
    /// Dock-preview peek draw rank above all windows (1 = lowest lifted); 0 keeps the order.
    pub lift: u8,
}

/// `xwayland_shell_v1` role, which pairs a surface with its X11 window.
#[derive(Default)]
pub struct XwaylandRole {
    pub role: bool,
    pub pending_serial: Option<u64>,
}

/// One `xdg_toplevel` or layer surface configure: the size in physical pixels and states.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Configure {
    pub w: i32,
    pub h: i32,
    pub active: bool,
    pub fullscreen: bool,
}

/// Sizes and states sent to the client.
#[derive(Default)]
pub struct Configures {
    pub next: Option<Configure>,
    pub sent: Option<Configure>,
    /// `xdg_toplevel` `suspended` as last sent (xdg-shell v6): hidden and shown by nothing.
    pub suspended: bool,
    /// Send the toplevel's current configure again (new serial, same state): its client
    /// repaints when its texture was lost and it has no other reason to commit.
    pub resend: bool,
}

/// `xdg_surface` window geometry: the part of the image that is the window, without shadows.
#[derive(Default)]
pub struct ContentArea {
    /// `set_window_geometry` as sent, logical; applied on commit.
    pub pending: Option<Rect>,
    /// Committed, logical.
    pub committed: Option<Rect>,
    /// In image pixels, clamped to the image; `None` is the whole image.
    pub pixels: Option<Rect>,
}
