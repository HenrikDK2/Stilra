//! Keyboard and pointer state for the compositor's workspace overview.

pub(crate) mod chrome;
pub(crate) mod input;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_window::overview::OverviewState;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_window::overview::OverviewTestsState;
#[cfg(feature = "unit-tests")]
pub(crate) use wm_window::overview::scene::Scene;

#[cfg(feature = "unit-tests")]
pub(crate) use wm_state::anim::overview::Session;
