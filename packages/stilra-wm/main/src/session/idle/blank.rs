//! Blanking lives in `wm_ops_base`; its tests need the whole compositor.

#[cfg(feature = "unit-tests")]
pub(crate) use wm_ops_base::idle::blank::IdleBlankState;

#[cfg(feature = "unit-tests")]
mod tests;
