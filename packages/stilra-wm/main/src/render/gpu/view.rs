//! Per-monitor renderer images live in `wm_gpu_paint::view`.
pub(crate) use wm_gpu_paint::view::GpuViewRenderer;

#[cfg(feature = "unit-tests")]
mod tests;
