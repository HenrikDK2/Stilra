//! Starting a share write lives in `wm-capture-model`; this keeps its tests.

#[cfg(feature = "unit-tests")]
pub(crate) mod tests;

#[cfg(feature = "unit-tests")]
pub(super) use wm_capture_model::pace::Delivery;
#[cfg(feature = "unit-tests")]
pub(super) use wm_capture_model::pace::copy::deliver;
use wm_capture_model::pace::copy::embedded_cursor;
