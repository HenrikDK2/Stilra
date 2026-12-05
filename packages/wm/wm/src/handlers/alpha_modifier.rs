//! `wp_alpha_modifier_v1`: a per-surface opacity multiplier.
//!
//! The factor follows the buffer's commit boundaries and folds into the
//! surface's effective window opacity (`State::resolve_effects`), so every
//! compose path (software, effects, Vulkan, capture) already honors it and
//! no frame allocates for it.
use super::staged::Staged;
use super::*;
use wayland_protocols::wp::alpha_modifier::v1::server::{
    wp_alpha_modifier_surface_v1 as modifier, wp_alpha_modifier_v1 as manager,
};

/// Multiplier meaning "no change": the full 32-bit range.
pub const OPAQUE: u32 = u32::MAX;

/// The surface's factor as a percentage of full opacity, rounded.
pub fn percent(factor: &Staged<u32>) -> u8 {
    let scaled = u64::from(factor.current()) * 100 + u64::from(OPAQUE) / 2;

    (scaled / u64::from(OPAQUE)) as u8
}

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, manager::WpAlphaModifierV1, _>(1, ());
}

global!(manager::WpAlphaModifierV1);

requests!(
    manager::WpAlphaModifierV1,
    (),
    |state, object, req, _data, init| {
        if let manager::Request::GetSurface { id, surface } = req {
            init.init(id, surface.clone());

            if let Some(surface) = state.surface_mut(&surface)
                && !surface.alpha_modifier.claim()
            {
                object.post_error(
                    manager::Error::AlreadyConstructed,
                    "surface already has an alpha modifier",
                );
            }
        }
    }
);

requests!(
    modifier::WpAlphaModifierSurfaceV1,
    wl_surface::WlSurface,
    |state, object, req, resource, _init| {
        let Some(surface) = state.surface_mut(resource) else {
            if matches!(req, modifier::Request::SetMultiplier { .. }) {
                object.post_error(
                    modifier::Error::NoSurface,
                    "the surface has been destroyed",
                );
            }

            return;
        };

        match req {
            modifier::Request::SetMultiplier { factor } => {
                surface.alpha_modifier.pending = Some(factor);
            }
            modifier::Request::Destroy => surface.alpha_modifier.release(OPAQUE),
            _ => {}
        }
    }
);
