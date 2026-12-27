//! Compositor configuration and validation shared by startup and live reconfiguration.

#![forbid(unsafe_code)]

pub mod config;
use wm_core_api::{action, keymap, layout, workspace};
