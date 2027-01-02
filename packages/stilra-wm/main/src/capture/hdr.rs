//! Lives in `wm_render`; its tests need the whole compositor.

#[cfg(feature = "unit-tests")]
pub(crate) use wm_render::capture_hdr::HdrCapture;

#[cfg(feature = "unit-tests")]
mod tests;
