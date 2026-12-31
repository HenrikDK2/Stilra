#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]
//! The picker without Wayland surfaces: catalog, choice model, layout, hit
//! testing, keyboard and pointer input, painting and the shortcut dialog.
//! `wm-portal-picker` hosts it on overlay surfaces.

#[doc(hidden)]
pub mod bench_api;
pub mod bind;
pub mod data;
pub mod glob;
pub mod hit;
pub mod images;
pub mod keys;
pub mod layout;
pub mod model;
pub mod paint;
pub mod pointer;
mod preselect;
pub mod settings;
pub mod source;
pub mod trigger;
pub mod ui;
