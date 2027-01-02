//! Compositor configuration and validation shared by startup and live reconfiguration.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

#![forbid(unsafe_code)]

pub mod config;
use wm_core_api::{action, keymap, layout, workspace};
