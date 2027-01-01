//! Starting a share write lives in `wm-capture-model`; this keeps its tests.

#[cfg(feature = "unit-tests")]
mod tests;

pub(super) use wm_capture_model::pace::Delivery;
#[cfg(feature = "unit-tests")]
use wm_capture_model::pace::copy::embedded_cursor;
pub(super) use wm_capture_model::pace::copy::{INLINE_BYTES, deliver, slot_pointer};
pub(in crate::capture) use wm_capture_model::pace::finish;
