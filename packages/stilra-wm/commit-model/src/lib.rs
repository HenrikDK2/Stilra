//! Values the commit path keeps between requests: buffers waiting for release, fences,
//! timing, hints and placement rules. No `State`.
//!
//! Behavior: `docs/development/architecture.md`. The compositor behaviour that needs `State`
//! or its surfaces stays in `stilra-wm` (`commit/`).

#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]

pub mod content_hints;
pub mod copier;
pub mod cursor_pixels;
pub mod direct;
pub mod downscale;

pub mod fallback;
pub mod feedback;
pub mod frames;
pub mod gate;
pub mod hdr_image;
pub mod hints;
pub mod placement_error;
pub mod queue;
pub mod readback;
pub mod release;
pub mod representation;
pub mod sampling;
pub mod shm_source;
pub mod shm_state;
pub mod subsurface;
pub mod surface_image;
pub mod sync;
pub mod syncobj;
pub mod timing;
pub mod viewport;
pub mod warm;
