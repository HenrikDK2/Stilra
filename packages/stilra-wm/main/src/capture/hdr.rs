//! Lives in `wm_render`; its tests need the whole compositor.

pub(crate) use wm_render::capture_hdr::HdrCapture;

#[cfg(feature = "unit-tests")]
mod tests;
