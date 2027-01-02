use wayland_server::DisplayHandle;

/// The session globals, in the order they are advertised.
pub(super) fn register(display: &DisplayHandle) {
    wm_proto_base::handlers::session::idle_notify::register(display);
    wm_proto_base::handlers::session::idle_inhibit::register(display);
    wm_lifecycle::session_lock::register(display);
    wm_dispatch_base::security_context::register(display);
    wm_proto_base::handlers::session::system_bell::register(display);
}
