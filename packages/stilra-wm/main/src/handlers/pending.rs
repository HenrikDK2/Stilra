//! The pending-state marking lives in `wm_dispatch_base::pending`; its test needs the compositor.

pub(crate) use wm_dispatch_base::pending::{BoundSurface, mark, note};
#[cfg(feature = "unit-tests")]
pub(crate) use wm_dispatch_base::pending::{buffers, target};

#[cfg(feature = "unit-tests")]
mod tests;
