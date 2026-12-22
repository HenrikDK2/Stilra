//! Window-manager model below the compositor: bindings, configuration, layouts,
//! focus, floating geometry and the trace vocabulary and sink. No unsafe code.

#![forbid(unsafe_code)]

pub mod action;
pub mod config;
pub mod damage;
pub mod floating;
pub mod focus;
pub mod keymap;
pub mod layout;
pub mod phase;
pub mod pixels;
pub mod sprite;
pub mod text;
pub mod trace;
