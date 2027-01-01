//! Compositor view values built from the loaded config: the window style, the
//! message banner, the animated window rectangle and small render values. No `State`.

#![forbid(unsafe_code)]

pub mod animation_path;
pub mod coverage;
pub mod hdr_icc;
pub mod overlay;
pub mod parallel;
pub mod style;
