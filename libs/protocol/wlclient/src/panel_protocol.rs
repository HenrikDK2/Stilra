//! Client bindings for the compositor's private panel protocol.

// The scanner macros do not register the XML as a build input; including it
// makes cargo rebuild the bindings when the protocol changes.
const _: &[u8] = include_bytes!("../protocols/wm-panel-v1.xml");

pub mod panel {
    use ::wayland_client;
    use stilra_share_protocol::client::wm_share_session_v1;
    use wayland_protocols::xdg::activation::v1::client::xdg_activation_token_v1;
    mod __interfaces {
        use stilra_share_protocol::client::__interfaces::*;
        use wayland_protocols::xdg::activation::v1::client::__interfaces::*;
        wayland_scanner::generate_interfaces!("protocols/wm-panel-v1.xml");
    }

    use __interfaces::*;
    wayland_scanner::generate_client_code!("protocols/wm-panel-v1.xml");
}
