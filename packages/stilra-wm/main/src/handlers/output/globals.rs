//! The output globals live in `wm_dispatch_base`; their bounds tests need the compositor.

#[cfg(feature = "unit-tests")]
pub(crate) use wm_dispatch_base::output_globals::MAX_OUTPUTS_PER_CLIENT;

#[cfg(feature = "unit-tests")]
mod bounds_tests;
