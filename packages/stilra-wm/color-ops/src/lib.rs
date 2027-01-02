//! Output colour over `State`: reference white, brightness, night light, the HDR output and the SDR stage.

#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]

pub mod brightness_white;
pub mod color_control;
pub mod hdr_switch;
pub mod night_light;
pub mod output_color;
pub mod panel_color;
pub mod sdr_output;
pub mod white_ease;

#[cfg(test)]
mod state_tests;
