//! The GPU scene: what a frame draws, in which order, and what the renderer
//! keeps between frames.

#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]
pub mod cursor;
pub mod effects;
#[cfg(feature = "testing")]
pub mod emulated;
pub mod hdr;
pub mod hdr_scene;
pub mod lazy;
pub mod occlusion;
pub mod overview;
pub mod retention;
pub mod scene;
pub mod shadow;
