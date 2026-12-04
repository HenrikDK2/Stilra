//! Client bindings for wm's private share protocols.

/// `wm_share_v1`: the portal's private connection to wm.
pub use share_protocol::client as share;

/// `wm_share_launcher_v1`: public global used by `wm-portal --ensure`.
pub mod launcher {
    use wayland_client;

    pub mod __interfaces {
        wayland_scanner::generate_interfaces!("../compositor/protocols/wm-share-launcher-v1.xml");
    }

    use self::__interfaces::*;

    wayland_scanner::generate_client_code!("../compositor/protocols/wm-share-launcher-v1.xml");
}
