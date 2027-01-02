//! The shell-side state types `State` holds: protocol objects and what clients told
//! them. No `State`; the handlers that drive them stay in the compositor.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

#![forbid(unsafe_code)]

pub mod activation;
pub mod data_control;
pub mod foreign_toplevel;
pub mod input_method;
pub mod listeners;
pub mod panel;
pub mod popup;
pub mod positioner;
pub mod selection;
pub mod shell;
pub mod workspace;
