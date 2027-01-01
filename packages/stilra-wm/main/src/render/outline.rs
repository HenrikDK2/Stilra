//! Rounded corner detection lives in `wm_window::outline`.

pub(crate) use wm_state::Outline;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_surface_model::look::Corners;
#[cfg(feature = "unit-tests")]
pub(super) use wm_window::outline::corner_probe_area;
