//! What the compositor state holds of KMS scanout: the direct-scanout record with its
//! plane request, framebuffer imports, composed targets, dumb buffers, cursor plane and
//! the framebuffers retired by a replaced session. No `State`.

#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]

pub mod buffer;
pub mod color_restore;
pub mod composed;
pub mod cursor;
pub mod damage_clips;
pub mod direct;
pub mod dumb_gauge;
pub mod flip_mode;
pub mod imports;
pub mod retirement;
pub mod scanout;
pub mod views;
