//! Generated bindings for wm's private `wm_share_v1` protocol.
//!
//! The bindings are generated in `stilra-protocols`. Enable `client` for the portal side and
//! `server` for the compositor side:
//!
//! ```ignore
//! use stilra_share_protocol::client::wm_share_v1::WmShareV1;
//! ```

pub mod picker;
#[cfg(feature = "thumbnails")]
pub mod pixels;

#[cfg(feature = "thumbnail-client")]
pub mod thumbnail;

#[cfg(feature = "client")]
pub use stilra_protocols::client::share as client;

#[cfg(feature = "server")]
pub use stilra_protocols::server::share as server;
