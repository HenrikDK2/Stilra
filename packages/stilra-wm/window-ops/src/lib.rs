//! What happens to windows and surfaces over their life: arranging, the overview's controls,
//! roles being reset and unmapped, and moving windows by dragging them.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::let_underscore_must_use))]
#![forbid(unsafe_code)]

// The modules here share this vocabulary through `use super::*`.
use wayland_server::Resource;
use wayland_server::protocol::wl_surface::WlSurface;
use wm_core_api::damage::Damage;
use wm_state::{Decoration, FocusIndicator, Material, State, Surface};
use wm_surface_model::size_sync::SizeSync;
use wm_trace_model::Event;

pub mod arrange;
pub mod discard_image;
pub mod drag;
pub mod indicator;
pub mod lifecycle;
pub mod overview;
pub mod panel;
pub mod shortcut_recorder;
pub mod window;
