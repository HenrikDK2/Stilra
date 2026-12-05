//! Client bindings for wm's private share protocols.

/// `wm_share_v1`: the portal's private connection to wm.
pub use stilra_share_protocol::client as share;

/// `wm_share_launcher_v1`: public global used by `wm-portal --ensure`.
pub mod launcher {
    use wayland_client;

    // Rebuild the bindings when the XML changes (the scanner does not track it).
    const _: &[u8] =
        include_bytes!("../../../../../compositor/wm/wm/protocols/wm-share-launcher-v1.xml");

    pub mod __interfaces {
        wayland_scanner::generate_interfaces!(
            "../../../compositor/wm/wm/protocols/wm-share-launcher-v1.xml"
        );
    }

    use self::__interfaces::*;

    wayland_scanner::generate_client_code!(
        "../../../compositor/wm/wm/protocols/wm-share-launcher-v1.xml"
    );
}
