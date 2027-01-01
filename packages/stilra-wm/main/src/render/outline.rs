//! Rounded corner detection lives in `wm_window::outline`.

pub(crate) use wm_state::Outline;
pub(crate) use wm_surface_model::look::Corners;
pub(super) use wm_window::outline::{corner_probe_area, corners_from_surface};
