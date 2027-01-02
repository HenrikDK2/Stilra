//! How the next page flip of a head is asked for.

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FlipMode {
    Vsync,
    Async,
    AsyncRejected,
}
