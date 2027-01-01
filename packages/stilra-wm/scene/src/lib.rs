//! What a frame shows behind and instead of surfaces: effect geometry, capture exclusions and
//! their underlay, the desktop fill, and the SDR shadows of HDR surfaces.

#![forbid(unsafe_code)]

pub mod effects;
pub mod exclude;
pub mod fill;
pub mod mirror;
pub mod pixels;
pub mod shadows;
pub mod underlay;
