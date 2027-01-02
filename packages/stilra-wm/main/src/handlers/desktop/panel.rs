//! `wm_panel_v1`, the private protocol of the launched panel.

pub(crate) use wm_links::panel_batch as capture;
pub(crate) mod flush;
pub(crate) mod hold;
pub(crate) mod icons;
pub(crate) mod keyboard;
pub(crate) mod launch;
mod peek;
#[cfg(feature = "unit-tests")]
mod preview_tests;
pub(crate) mod primary;
pub(crate) mod requests;
pub(crate) mod show;
mod sketch;
