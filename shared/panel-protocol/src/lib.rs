//! Client bindings for the compositor's private panel protocol.
pub mod panel {
    use ::wayland_client;
    mod __interfaces {
        wayland_scanner::generate_interfaces!(
            "../../packages/wm/compositor/protocols/wm-panel-v1.xml"
        );
    }

    use __interfaces::*;
    wayland_scanner::generate_client_code!(
        "../../packages/wm/compositor/protocols/wm-panel-v1.xml"
    );
}
