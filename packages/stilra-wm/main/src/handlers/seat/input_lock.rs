//! Lives in `wm_proto_base`; its tests need the whole compositor.
pub(crate) use wm_proto_base::handlers::seat::input_lock::*;

#[cfg(feature = "unit-tests")]
mod geometry_tests;

#[cfg(feature = "unit-tests")]
mod tests;
#[cfg(feature = "unit-tests")]
mod relative {
    pub(super) use wm_proto_base::handlers::seat::input_lock::relative::MAX_RELATIVE_POINTERS_PER_CLIENT;
    mod tests;
}
