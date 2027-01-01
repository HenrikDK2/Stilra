//! The candidate-window role of a surface.

use wayland_protocols_misc::zwp_input_method_v2::server::{
    zwp_input_method_v2 as method_object, zwp_input_popup_surface_v2 as popup_object,
};

/// The popup role of a surface.
pub struct PopupRole {
    /// A later registration, even on the same connection, cannot inherit this role.
    pub method: method_object::ZwpInputMethodV2,
    pub role: popup_object::ZwpInputPopupSurfaceV2,
    /// Last `text_input_rectangle` sent, in popup-local logical coordinates.
    pub sent: Option<(i32, i32, i32, i32)>,
}
