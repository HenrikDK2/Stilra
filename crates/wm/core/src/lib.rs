//! Pure window-manager model: bindings, configuration, layouts, focus and
//! floating geometry. No I/O, no dependencies, no unsafe code.

#![forbid(unsafe_code)]

pub mod action;
pub mod config;
pub mod floating;
pub mod focus;
pub mod keymap;
pub mod layout;
