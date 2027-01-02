//! What a frame shows behind and instead of surfaces: effect geometry, capture exclusions and
//! their underlay, the desktop fill, and the SDR shadows of HDR surfaces.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

#![forbid(unsafe_code)]

pub mod effects;
pub mod exclude;
pub mod fill;
pub mod mirror;
pub mod pixels;
pub mod shadows;
pub mod underlay;
