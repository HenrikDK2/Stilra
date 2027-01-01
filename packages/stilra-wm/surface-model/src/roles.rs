//! What the shell protocols say about a surface: window, layer and drag icon. No `State`.

use crate::layer_layout::LayerLayout;
use wayland_protocols::xdg::shell::server::xdg_toplevel::XdgToplevel;
use wayland_protocols_wlr::layer_shell::v1::server::zwlr_layer_surface_v1::ZwlrLayerSurfaceV1;
use wm_core_api::{floating::Limits, layout::Rect};

/// A window, native or X11: its identity and what it asked for.
#[derive(Default)]
pub struct WindowRole {
    pub toplevel: Option<XdgToplevel>,
    pub app_id: Option<String>,
    /// `xdg_toplevel_tag_v1` tag; app rules labeled `tag:<name>` match it.
    pub tag: Option<String>,
    pub title: String,
    /// Physical pixels at the surface's scale.
    pub limits: Limits,
    /// As the client sent them, in logical pixels; X11 limits are physical in both.
    pub pending_limits: Limits,
    pub parent_id: Option<u32>,
    /// An `xdg_dialog_v1` marked this toplevel modal for its parent.
    pub modal: bool,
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
