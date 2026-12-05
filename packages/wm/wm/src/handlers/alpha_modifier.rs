//! `wp_alpha_modifier_v1`: a per-surface opacity multiplier.
//!
//! The factor follows the buffer's commit boundaries and folds into the
//! surface's effective window opacity (`State::resolve_effects`), so every
//! compose path (software, effects, Vulkan, capture) already honors it and
//! no frame allocates for it.
use super::*;
use wayland_protocols::wp::alpha_modifier::v1::server::{
    wp_alpha_modifier_surface_v1 as modifier, wp_alpha_modifier_v1 as manager,
};

/// Multiplier meaning "no change": the full 32-bit range.
const OPAQUE: u32 = u32::MAX;

/// Surface-owned multiplier state.
pub struct AlphaModifier {
    active: bool,
    pub pending: Option<u32>,
    pub cached: Option<u32>,
    current: u32,
}

impl Default for AlphaModifier {
    fn default() -> Self {
        Self {
            active: false,
            pending: None,
            cached: None,
            current: OPAQUE,
        }
    }
}

impl AlphaModifier {
    /// Same commit boundaries as the buffer: subsurfaces wait in the cache slot.
    pub fn commit_slot(&mut self, subsurface: bool) -> &mut Option<u32> {
        if subsurface {
            &mut self.cached
        } else {
            &mut self.pending
        }
    }

    /// Makes a taken slot the current factor; true when it changed.
    pub fn apply(&mut self, factor: u32) -> bool {
        std::mem::replace(&mut self.current, factor) != factor
    }

    /// The factor as a percentage of full opacity, rounded.
    pub fn percent(&self) -> u8 {
        let scaled = u64::from(self.current) * 100 + u64::from(OPAQUE) / 2;

        (scaled / u64::from(OPAQUE)) as u8
    }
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

            if let Some(surface) = state.surface_mut(&surface) {
                if surface.alpha_modifier.active {
                    object.post_error(
                        manager::Error::AlreadyConstructed,
                        "surface already has an alpha modifier",
                    );
                } else {
                    surface.alpha_modifier.active = true;
                }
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
            modifier::Request::Destroy => {
                surface.alpha_modifier.active = false;
                surface.alpha_modifier.pending = Some(OPAQUE);
            }
            _ => {}
        }
    }
);
