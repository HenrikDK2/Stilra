//! Panel keyboard, pointer, rail, and cursor shape input routing on `panel_render::Screen`.
#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod cursor;
pub mod keyboard;
pub mod pointer;
pub mod rail;

/// The panel surface input arrived on: its output, and whether it is the popup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SurfaceKey {
    pub output: u32,
    pub popup: bool,
}
