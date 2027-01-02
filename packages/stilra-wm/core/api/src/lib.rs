//! Shared compositor geometry, bindings, workspaces, damage, pixels and tracing.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]
#![forbid(unsafe_code)]

pub mod action;
pub mod damage;
pub mod floating;
pub mod keymap;
pub mod layout;
pub mod phase;
pub mod pixels;
pub mod spare;
pub mod sprite;
pub mod text;
pub mod trace;
pub mod workspace;
