//! Explicit sync lives in `wm_window::syncobj`; the release points' tests need the whole
//! compositor.

pub(crate) mod acquire;
pub(crate) mod release;

pub(crate) use wm_window::syncobj::{ShownAcquire, SyncobjSurfaceOps};
