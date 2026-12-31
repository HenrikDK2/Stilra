//! `wm-portal`: xdg-desktop-portal backend for wm (decision 0004).
//!
//! D-Bus side of screen sharing: ScreenCast v6, Screenshot v3,
//! Request and Session objects, caller check, grants, PermissionStore cleanup,
//! session environment push, app scopes and the `--ensure` activation helper.
//! PipeWire production and the picker plug in behind `streams` and `picker`.
#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]

pub mod bench_api;
pub mod capture;
mod compositor;
mod dbus;
pub mod permissions;
pub mod session;
pub use wm_portal_picker as picker;
mod screencast;
mod screenshot;
mod shortcuts;
use wm_portal_picker::slot;

pub use crate::dbus::portal::serve;
pub use crate::session::ensure::{ensure, exit_status as ensure_exit_status};
