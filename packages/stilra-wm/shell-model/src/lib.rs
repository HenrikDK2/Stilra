//! The shell-side state types `State` holds: protocol objects and what clients told
//! them. No `State`; the handlers that drive them stay in the compositor.

#![forbid(unsafe_code)]

pub mod input_method;
