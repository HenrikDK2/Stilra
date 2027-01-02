//! The KMS side of scanout: atomic commits, buffer retirement and the dumb-buffer idle streak.
pub mod dumb_idle;
pub mod retirement;
pub mod session;
pub use session::apply;
