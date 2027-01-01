//! This crate's Wayland user data wrapper.
//!
//! A `Dispatch` impl for `State` outside `State`'s crate is legal only when its user
//! data is a type of the implementing crate (orphan rule), and a generic wrapper from a lower crate
//! is still foreign. So every crate that implements handlers declares its own [`Data`],
//! and user data that is not declared next to its handlers is carried in it.
//!
//! Looking an object up with the wrong type compiles and returns `None`: read wrapped
//! data through this type. `tests/unit/user_data.rs` rejects lookups of types no handler
//! declares.

/// User data `T`, as a type of this crate.
#[derive(Debug, Default)]
pub(crate) struct Data<T>(pub(crate) T);

impl<T> std::ops::Deref for Data<T> {
    type Target = T;

    #[inline]
    fn deref(&self) -> &T {
        &self.0
    }
}
