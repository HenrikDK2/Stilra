//! What X11 clients ask of compositor windows: interactive moves and resizes, visibility,
//! activation, unmap and destroy.

#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]

pub mod interactive;
pub mod visibility;
