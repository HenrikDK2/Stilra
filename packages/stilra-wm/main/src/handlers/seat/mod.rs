pub(super) mod core;
pub(crate) mod cursor_shape;
pub(crate) mod input_lock;
pub(crate) mod input_method;
pub(crate) mod pointer_gestures;
pub(crate) mod tablet;
pub(super) mod virtual_keyboard;
pub(super) mod virtual_pointer;

use wayland_server::DisplayHandle;

/// The seat globals advertised together, in this order.
pub(super) fn register(display: &DisplayHandle) {
    cursor_shape::register(display);
    input_lock::register(display);
    input_method::register(display);
}
