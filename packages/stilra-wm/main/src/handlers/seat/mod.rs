pub(crate) mod input_method;

use wayland_server::DisplayHandle;

/// The seat globals advertised together, in this order.
pub(super) fn register(display: &DisplayHandle) {
    wm_proto_base::handlers::seat::cursor_shape::register(display);
    wm_proto_base::handlers::seat::input_lock::register(display);
    input_method::register(display);
}
