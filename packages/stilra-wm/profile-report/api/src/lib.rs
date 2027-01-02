//! Diagnostics and memory maintenance without loading the frame reporter.

#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]

pub mod opt;
pub mod private;
pub mod scanout;
pub mod shm_routes;
pub mod trim;
pub mod ux;
