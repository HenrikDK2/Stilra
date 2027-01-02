//! Pointer delivery, layer placement, X button forwarding and the tile drop preview.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]

pub mod drag {
    pub mod preview;
}
pub mod input {
    pub mod pointer;
}
pub mod window_management {
    pub mod layers;
}
pub mod xwayland {
    pub mod buttons;
}
