//! Window-manager model below the compositor: bindings, configuration, layouts,
//! focus, floating geometry and the trace vocabulary and sink. No unsafe code.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

#![forbid(unsafe_code)]

pub use wm_core_api::{
    action, damage, floating, keymap, layout, phase, pixels, sprite, text, trace,
};
pub use wm_desktop_model::focus;
pub use wm_settings::config;
