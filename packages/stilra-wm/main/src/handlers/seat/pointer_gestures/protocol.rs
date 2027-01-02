//! Lives in `wm_proto_base`; its tests need the whole compositor.
pub(crate) use wm_proto_base::handlers::seat::pointer_gestures::protocol::*;

#[cfg(feature = "unit-tests")]
mod tests;
