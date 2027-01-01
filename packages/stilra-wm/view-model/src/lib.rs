//! Compositor view values built from the loaded config: the window style, the
//! message banner, the animated window rectangle, the night light, the HDR output settings,
//! the color control overrides, the SDR white ease, the SDR output stage, the HDR output stage
//! and small render
//! values. No `State`.

#![forbid(unsafe_code)]

pub mod animation_path;
pub mod color_control;
pub mod coverage;
pub mod hdr_icc;
pub mod hdr_white;
pub mod night_light;
pub mod output_color;
pub mod output_kernel;
pub mod overlay;
pub mod parallel;
pub mod sdr_stage;
pub mod style;
pub mod white_ease;
