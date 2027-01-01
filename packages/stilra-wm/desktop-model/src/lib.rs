//! The window model: desktops, workspaces, monitors, tiling and focus. No unsafe code.
//!
//! `wm-core` re-exports it. It is a crate of its own because a library may not depend on
//! `wm-core`, which has an API sibling.

#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::let_underscore_must_use)]

pub mod focus;

#[cfg(test)]
use wm_core_api::keymap;
use wm_core_api::{action, floating, layout};
use wm_settings::config;
