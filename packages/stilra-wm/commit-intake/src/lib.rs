//! What commits and capture clients hand the compositor: cursor surfaces, sampled dma-bufs, lazy uploads, downscale snapshots.

#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]

pub mod colors;
pub mod configure;
pub mod cursor_surface;
pub mod lazy_renderer;
pub mod sampled;
pub mod snapshot;
pub mod surface_scale;
