//! Generated bindings for wm's private `wm_share_v1` protocol.
//!
//! The XML lives in this crate. Enable `client` for the portal side and
//! `server` for the compositor side:
//!
//! ```ignore
//! use stilra_share_protocol::client::wm_share_v1::WmShareV1;
//! ```

// The scanner macros do not register the XML as a build input; including it
// makes cargo rebuild the bindings when the protocol changes.
const _: &[u8] = include_bytes!("../protocols/wm-share-v1.xml");

pub mod picker;
#[cfg(feature = "thumbnails")]
pub mod pixels;

#[cfg(feature = "thumbnail-client")]
pub mod thumbnail;

#[cfg(feature = "client")]
pub mod client {
    use ::wayland_client;

    #[doc(hidden)]
    pub mod __interfaces {
        wayland_scanner::generate_interfaces!("protocols/wm-share-v1.xml");
    }

    use __interfaces::*;
    wayland_scanner::generate_client_code!("protocols/wm-share-v1.xml");
}

#[cfg(feature = "server")]
pub mod server {
    use ::wayland_server;

    mod __interfaces {
        wayland_scanner::generate_interfaces!("protocols/wm-share-v1.xml");
    }

    use __interfaces::*;
    wayland_scanner::generate_server_code!("protocols/wm-share-v1.xml");
}
