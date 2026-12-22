//! `wp_alpha_modifier_v1`: a per-surface opacity multiplier.
//!
//! The factor follows the buffer commit and multiplies rule and animation opacity.
use crate::handlers::*;
use wayland_protocols::wp::alpha_modifier::v1::server::{
    wp_alpha_modifier_surface_v1 as modifier, wp_alpha_modifier_v1 as manager,
};

/// Multiplier meaning "no change": the full 32-bit range.
pub const OPAQUE: u32 = u32::MAX;

use crate::state::Surface;

impl Surface {
    pub(crate) fn full_opacity(&self) -> bool {
        self.material.effects.opacity == 100 && self.hints.alpha_modifier.current() == OPAQUE
    }
}

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, manager::WpAlphaModifierV1, _>(1, ());
}

global!(manager::WpAlphaModifierV1);

surface_extension!(
    manager::WpAlphaModifierV1,
    GetSurface,
    |surface| surface.hints.alpha_modifier.claim(),
    manager::Error::AlreadyConstructed,
    "surface already has an alpha modifier",
);

requests!(
    modifier::WpAlphaModifierSurfaceV1,
    wl_surface::WlSurface,
    |state, object, req, resource, _init| {
        let Some(surface) = state.surface_mut(resource).filter(|_| resource.is_alive()) else {
            if matches!(req, modifier::Request::SetMultiplier { .. }) {
                object.post_error(modifier::Error::NoSurface, "the surface has been destroyed");
            }

            return;
        };

        match req {
            modifier::Request::SetMultiplier { factor } => {
                surface.hints.alpha_modifier.pending = Some(factor);
            }
            modifier::Request::Destroy => surface.hints.alpha_modifier.release(OPAQUE),
            _ => {}
        }
    }
);
