//! Compositor view values built from the loaded config: the window style, the
//! message banner, the animated window rectangle, the night light, the HDR output settings,
//! the color control overrides, the SDR white ease, the SDR and HDR output stages and
//! the frame clock, small render values and the login's log lines. No `State`.

#![forbid(unsafe_code)]

pub mod animation_path;
pub mod color_control;
pub mod coverage;
pub mod frame_clock;
pub mod hdr_icc;
pub mod hdr_white;
pub mod login_note;
pub mod night_light;
pub mod output_color;
pub mod output_kernel;
pub mod overlay;
pub mod parallel;
pub mod sdr_stage;
pub mod style;
pub mod white_ease;
