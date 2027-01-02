//! Explicit sync lives in `wm_window::syncobj`; the release points' tests need the whole
//! compositor.

pub(crate) use wm_window::syncobj::{ShownAcquire, SyncobjSurfaceOps};
