//! What the shell protocols say about a surface; the popup roles name handler types.

use wayland_protocols::xdg::shell::server::xdg_popup::XdgPopup;
pub(crate) use wm_surface_model::roles::{
    Configure, Configures, ContentArea, DragIcon, LayerRole, StackOrder, WindowRole, XwaylandRole,
};

#[derive(Default)]
pub(crate) struct PopupRoles {
    pub(crate) xdg: Option<crate::handlers::Popup>,
    /// Unparented `xdg_popup` awaiting `zwlr_layer_surface_v1.get_popup` adoption.
    pub(crate) pending: Option<XdgPopup>,
    /// Input method popup role: shown by the cursor while an input method is active.
    pub(crate) input_method: Option<crate::handlers::input_method::PopupRole>,
}
