//! What the shell protocols say about a surface; the popup roles name handler types.

use wayland_protocols::xdg::shell::server::xdg_popup::XdgPopup;
use wm_core::layout::Rect;
pub(crate) use wm_surface_model::roles::{
    DragIcon, LayerRole, StackOrder, WindowRole, XwaylandRole,
};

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
