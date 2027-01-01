//! What happens to windows and surfaces over their life: arranging, layering, mapping, cleanup
//! and the pass that applies it. It changes `State` and drives the layers between the two.

// The modules below were `state` modules and share its vocabulary.
use crate::render::Damage;
use crate::state::*;
use crate::trace::{Event, Trace};
use wayland_server::Resource;
use wayland_server::protocol::wl_surface::WlSurface;
use wm_core::focus::Desktop;
use wm_core::layout::Rect;

pub(crate) mod arrange;
pub(crate) mod close;
pub(crate) mod indicator;
pub(crate) mod layers;
pub(crate) mod lifecycle;
pub(crate) mod overview;
pub(crate) use wm_links::panel_capture;
pub(crate) use wm_links::panel_capture_hold;
pub(crate) mod surface_scale;
pub(crate) mod toplevel;
pub(crate) mod window;
