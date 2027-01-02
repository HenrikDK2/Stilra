//! Lives in `wm_capture_ops::pace`; its tests need the whole compositor.
pub(crate) use wm_capture_ops::pace::*;

#[cfg(feature = "unit-tests")]
use copy::{Delivery, deliver};

#[cfg(feature = "unit-tests")]
mod copy;
#[cfg(feature = "unit-tests")]
mod tests;
