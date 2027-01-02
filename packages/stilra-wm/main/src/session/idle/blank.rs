//! Blanking lives in `wm_ops_base`; its tests need the whole compositor.

pub(crate) use wm_ops_base::idle::blank::IdleBlankState;

#[cfg(feature = "unit-tests")]
mod tests;
