//! What happens to windows and surfaces over their life: arranging, layering, mapping, cleanup
//! and the pass that applies it. It changes `State` and drives the layers between the two.

// The modules below were `state` modules and share its vocabulary.
use crate::{
    render::Damage,
    state::*,
    trace::{Event, Trace},
};
use wayland_server::{Resource, protocol::wl_surface::WlSurface};
use wm_core::{focus::Desktop, layout::Rect};

pub(crate) mod arrange;
pub(crate) mod layers;
pub(crate) mod lifecycle;
pub(crate) mod pass;
pub(crate) mod surface_scale;
pub(crate) mod window;
