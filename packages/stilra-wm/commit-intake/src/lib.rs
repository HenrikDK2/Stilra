//! What commits and capture clients hand the compositor: cursor surfaces, sampled dma-bufs, lazy uploads, downscale snapshots, capture streams and portal shortcuts.

#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]

pub mod cache;
pub mod colors;
pub mod cursor_surface;
pub mod damage;
pub mod hdr_stream;
pub mod lazy_renderer;
pub mod sampled;
pub mod shortcuts;
pub mod snapshot;
