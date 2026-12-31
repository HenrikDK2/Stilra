//! Client bindings for wm's private share protocols.

/// `wm_share_v1`: the portal's private connection to wm.
pub use stilra_share_protocol::client as share;

/// `wm_share_launcher_v1`: public global used by `wm-portal --ensure`.
pub use stilra_protocols::client::share_launcher as launcher;
