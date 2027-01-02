//! Compositor view values built from the loaded config: the window style, the
//! message banner, the animated window rectangle, the night light, the HDR output settings,
//! the color control overrides, the SDR white ease, the SDR and HDR output stages and
//! the frame clock, outputs and their settings, the HDR policy, color and lease protocol
//! objects, the overlays with their banner and bell flash, slow-frame counts, small
//! render values and the login's log lines. No `State`.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

#![forbid(unsafe_code)]

pub mod animation_path;
pub mod bell_flash;
pub mod color_control;
pub mod color_protocol;
pub mod coverage;
pub mod displays;
pub mod fake_leases;
pub mod frame_clock;
pub mod hdr_icc;
pub mod hdr_policy;
pub mod hdr_white;
pub mod login_note;
pub mod monitor_settings;
pub mod night_light;
pub mod notice;
pub mod output_color;
pub mod output_kernel;
pub mod overlay;
pub mod overlays;
pub mod parallel;
pub mod sdr_stage;
pub mod slow_frames;
pub mod style;
pub mod white_ease;
