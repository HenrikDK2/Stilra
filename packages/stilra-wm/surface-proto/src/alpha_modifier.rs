//! `wp_alpha_modifier_v1`: a per-surface opacity multiplier.
//!
//! The factor follows the buffer commit and multiplies rule and animation opacity.
use crate::user_data::Data;
use wayland_protocols::wp::alpha_modifier::v1::server::{
    wp_alpha_modifier_surface_v1 as modifier, wp_alpha_modifier_v1 as manager,
};
use wayland_server::protocol::wl_surface;
use wayland_server::{DisplayHandle, Resource};
use wm_commit::hints::OPAQUE;
use wm_state::State;

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, manager::WpAlphaModifierV1, _>(1, Data(()));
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
    Data<wl_surface::WlSurface>,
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
