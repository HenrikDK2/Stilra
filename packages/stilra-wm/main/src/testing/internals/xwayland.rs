//! Re-exports from `crate::xwayland` for the unit tests.
pub mod finish {
    pub use crate::xwayland::finish::XKeyFocusState;
}
pub mod host {
    pub use crate::xwayland::host::XwmState;
}
pub mod visibility {
    pub use crate::xwayland::visibility::handle_visibility_request;
    pub use crate::xwayland::visibility::x11_may_activate;
}
