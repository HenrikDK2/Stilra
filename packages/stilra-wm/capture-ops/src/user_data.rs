//! This crate's Wayland user data wrapper: a `Dispatch` impl for `State` is legal here
//! only when its user data is a type of this crate.

/// User data `T`, as a type of this crate.
#[derive(Debug, Default)]
pub struct Data<T>(pub T);

impl<T> std::ops::Deref for Data<T> {
    type Target = T;

    #[inline]
    fn deref(&self) -> &T {
        &self.0
    }
}
