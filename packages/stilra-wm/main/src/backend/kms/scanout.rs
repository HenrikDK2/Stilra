//! The KMS side of scanout: atomic commits, buffer retirement and the dumb-buffer idle streak.
pub(super) mod dumb_idle;
pub(crate) mod retirement;
pub(super) mod session;
pub(crate) use session::apply;
