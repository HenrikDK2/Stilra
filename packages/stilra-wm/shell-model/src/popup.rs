//! A surface's popup roles: the xdg popup, the one still waiting for a layer
//! surface to adopt it, and the input method's.

use crate::input_method::PopupRole;
use crate::positioner::Positioner;
use wayland_protocols::xdg::shell::server::xdg_popup::XdgPopup;
use wayland_server::protocol::wl_surface::WlSurface;
use wm_core_api::layout::Rect;
use wm_output::scale::Scale;

pub struct Popup {
    pub role: XdgPopup,
    pub parent: WlSurface,
    pub placement: Positioner,
    pub grabbed: bool,
    pub dismissed: bool,
    pub pending_configure: bool,
}

impl Popup {
    #[inline]
    pub fn placed(&self, parent: Rect, scale: Scale, bounds: Rect) -> Option<Rect> {
        (!self.dismissed).then(|| self.placement.to_physical(scale).rect(parent, bounds))
    }
}

#[derive(Default)]
pub struct PopupRoles {
    pub xdg: Option<Popup>,
    /// Unparented `xdg_popup` awaiting `zwlr_layer_surface_v1.get_popup` adoption.
    pub pending: Option<XdgPopup>,
    /// Input method popup role: shown by the cursor while an input method is active.
    pub input_method: Option<PopupRole>,
}
