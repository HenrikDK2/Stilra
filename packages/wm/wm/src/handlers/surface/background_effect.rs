// ext_background_effect_v1: the blur region is surface state applied at commit.
use super::compositor::RegionData;
use crate::handlers::*;
use wayland_protocols::ext::background_effect::v1::server::{
    ext_background_effect_manager_v1 as manager, ext_background_effect_surface_v1 as effect,
};

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, manager::ExtBackgroundEffectManagerV1, _>(1, ());
}

global!(manager::ExtBackgroundEffectManagerV1, |_state, object| {
    object.capabilities(manager::Capability::Blur);
});

surface_extension!(
    manager::ExtBackgroundEffectManagerV1,
    GetBackgroundEffect,
    |surface| surface.blur.claim(),
    manager::Error::BackgroundEffectExists,
    "surface already has a background effect object",
);

requests!(
    effect::ExtBackgroundEffectSurfaceV1,
    wl_surface::WlSurface,
    |state, object, req, resource, _init| {
        let Some(surface) = state.surface_mut(resource) else {
            if matches!(req, effect::Request::SetBlurRegion { .. }) {
                object.post_error(
                    effect::Error::SurfaceDestroyed,
                    "the surface has been destroyed",
                );
            }

            return;
        };

        match req {
            effect::Request::SetBlurRegion { region } => {
                let region = region
                    .and_then(|r| r.data::<RegionData>().map(|v| v.lock().unwrap().clone()))
                    .unwrap_or_default();
                surface.blur.pending = Some(region);
            }
            effect::Request::Destroy => surface.blur.release(),
            _ => {}
        }
    }
);
