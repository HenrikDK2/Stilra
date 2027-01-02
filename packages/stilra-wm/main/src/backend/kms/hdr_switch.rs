//! Lives in `wm_backend_display::hdr_switch`; its tests need the whole compositor.
use super::session::Session;
pub(crate) use wm_backend_display::hdr_switch::*;

pub(crate) type Parts<'a, 'k> = wm_backend_display::hdr_switch::Parts<'a, 'k, Session<'k>>;

#[cfg(feature = "unit-tests")]
mod tests;
