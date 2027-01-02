//! Output scale lives in `wm-output`; re-exported so `crate::scale::*` paths
//! keep working.

#[cfg(feature = "unit-tests")]
pub use wm_output::scale::*;
