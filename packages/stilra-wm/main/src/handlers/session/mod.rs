pub(super) mod idle_inhibit;
pub(super) mod idle_notify;
pub(crate) mod security_context;
pub(crate) mod session_lock;
pub(crate) mod system_bell;

use wayland_server::DisplayHandle;

/// The session globals, in the order they are advertised.
pub(super) fn register(display: &DisplayHandle) {
    idle_notify::register(display);
    idle_inhibit::register(display);
    session_lock::register(display);
    security_context::register(display);
    system_bell::register(display);
}
