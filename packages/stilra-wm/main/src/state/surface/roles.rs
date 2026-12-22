//! What the shell protocols say about a surface: window, popup, layer and drag icon.

use super::super::layers::LayerLayout;
use wayland_protocols::xdg::shell::server::{xdg_popup::XdgPopup, xdg_toplevel::XdgToplevel};
use wayland_protocols_wlr::layer_shell::v1::server::zwlr_layer_surface_v1::ZwlrLayerSurfaceV1;
use wm_core::{floating::Limits, layout::Rect};

/// A window, native or X11: its identity and what it asked for.
#[derive(Default)]
pub(crate) struct WindowRole {
    pub(crate) toplevel: Option<XdgToplevel>,
    pub(crate) app_id: Option<String>,
    /// `xdg_toplevel_tag_v1` tag; app rules labeled `tag:<name>` match it.
    pub(crate) tag: Option<String>,
    pub(crate) title: String,
    /// Physical pixels at the surface's scale.
    pub(crate) limits: Limits,
    /// As the client sent them, in logical pixels; X11 limits are physical in both.
    pub(crate) pending_limits: Limits,
    pub(crate) parent_id: Option<u32>,
    /// An `xdg_dialog_v1` marked this toplevel modal for its parent.
    pub(crate) modal: bool,
    pub(crate) initial_float: Option<bool>,
    pub(crate) ever_floated: bool,
    pub(crate) prefer_size: bool,
    pub(crate) anchor_buffer: (bool, bool),
    pub(crate) resize_serial: Option<u32>,
    /// Last keyboard focus for share restoration. Zero until first focus.
    pub(crate) focus_serial: u32,
    pub(crate) pass_combos: Vec<wm_core::config::Combo>,
}

/// Sizes and states sent to the client, as `(width, height, active, fullscreen)`.
#[derive(Default)]
pub(crate) struct Configures {
    pub(crate) next: Option<(i32, i32, bool, bool)>,
    pub(crate) sent: Option<(i32, i32, bool, bool)>,
    /// `xdg_toplevel` `suspended` as last sent (xdg-shell v6): hidden and shown by nothing.
    pub(crate) suspended: bool,
    /// Send the toplevel's current configure again (new serial, same state): its client
    /// repaints when its texture was lost and it has no other reason to commit.
    pub(crate) resend: bool,
}

/// `xdg_surface` window geometry: the part of the image that is the window, without shadows.
#[derive(Default)]
pub(crate) struct ContentArea {
    /// `set_window_geometry` as sent, logical `(x, y, w, h)`; applied on commit.
    pub(crate) pending: Option<(i32, i32, i32, i32)>,
    /// Committed, logical.
    pub(crate) committed: Option<(i32, i32, i32, i32)>,
    /// In image pixels, clamped to the image; `None` is the whole image.
    pub(crate) pixels: Option<Rect>,
}

#[derive(Default)]
pub(crate) struct PopupRoles {
    pub(crate) xdg: Option<crate::handlers::Popup>,
    /// Unparented `xdg_popup` awaiting `zwlr_layer_surface_v1.get_popup` adoption.
    pub(crate) pending: Option<XdgPopup>,
    /// Input method popup role: shown by the cursor while an input method is active.
    pub(crate) input_method: Option<crate::handlers::input_method::PopupRole>,
}

/// Layer-shell role: panels, wallpapers, launchers and notifications.
#[derive(Default)]
pub(crate) struct LayerRole {
    pub(crate) role: Option<ZwlrLayerSurfaceV1>,
    /// Empty for other roles.
    pub(crate) namespace: String,
    pub(crate) initial_stack: i8,
    pub(crate) layout: LayerLayout,
    pub(crate) pending_layout: LayerLayout,
    pub(crate) bounds: Rect,
    /// Output id the surface sits on; 0 for other roles.
    pub(crate) output: u32,
}

/// Drag-and-drop icon role.
#[derive(Default)]
pub(crate) struct DragIcon {
    pub(crate) role: bool,
    pub(crate) offset: (i32, i32),
    pub(crate) pending_offset: Option<(i32, i32)>,
}

/// Where a surface is in the drawing order.
#[derive(Default)]
pub(crate) struct StackOrder {
    /// Background -2, bottom -1, windows 0, top 1, overlay 2.
    pub(crate) layer: i8,
    /// The floating window whose stack this one is in; `None` for tiles.
    pub(crate) root: Option<u32>,
    /// Dock-preview peek draw rank above all windows (1 = lowest lifted); 0 keeps the order.
    pub(crate) lift: u8,
}

/// `xwayland_shell_v1` role, which pairs a surface with its X11 window.
#[derive(Default)]
pub(crate) struct XwaylandRole {
    pub(crate) role: bool,
    pub(crate) pending_serial: Option<u64>,
}
