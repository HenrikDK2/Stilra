//! The GPU scene: what a frame draws, in which order, and what the renderer
//! keeps between frames.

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
