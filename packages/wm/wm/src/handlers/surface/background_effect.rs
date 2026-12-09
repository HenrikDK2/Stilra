// Blur region requests become surface state on commit.
use super::compositor::RegionData;
use crate::effects::Region;
use crate::handlers::*;
use wayland_server::protocol::wl_region;
use wm_core::layout::Rect;

mod kde {
    use ::wayland_server;
    use wayland_server::protocol::*;

    const _: &[u8] = include_bytes!("../../../protocols/blur.xml");

    mod __interfaces {
        use wayland_server::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("protocols/blur.xml");
    }

    use __interfaces::*;
    wayland_scanner::generate_server_code!("protocols/blur.xml");
}

use kde::{org_kde_kwin_blur as kde_effect, org_kde_kwin_blur_manager as kde_manager};
use wayland_protocols::ext::background_effect::v1::server::{
    ext_background_effect_manager_v1 as manager, ext_background_effect_surface_v1 as effect,
};

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, manager::ExtBackgroundEffectManagerV1, _>(1, ());
    display.create_global::<State, kde_manager::OrgKdeKwinBlurManager, _>(1, ());
}

global!(manager::ExtBackgroundEffectManagerV1, |_state, object| {
    object.capabilities(manager::Capability::Blur);
});

surface_extension!(
    manager::ExtBackgroundEffectManagerV1,
    GetBackgroundEffect,
    |surface| surface.blur.claim_ext(),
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
                surface.blur.pending = Some(snapshot(region).unwrap_or_default());
            }
            effect::Request::Destroy => surface.blur.release(),
            _ => {}
        }
    }
);

fn snapshot(region: Option<wl_region::WlRegion>) -> Option<Region> {
    region.and_then(|region| {
        region
            .data::<RegionData>()
            .map(|data| data.lock().unwrap().clone())
    })
}

fn kde_region(region: Option<wl_region::WlRegion>) -> Region {
    let mut region = snapshot(region).unwrap_or_default();

    // KWin treats an empty region as full-surface blur. Bounds are clipped
    // during composition, including after a surface resize.
    if region.is_empty() {
        region.add(Rect::new(0, 0, i32::MAX, i32::MAX));
    }

    region
}

global!(kde_manager::OrgKdeKwinBlurManager);

requests!(
    kde_manager::OrgKdeKwinBlurManager,
    (),
    |state, _object, request, _data, init| {
        match request {
            kde_manager::Request::Create { id, surface } => {
                let blur = init.init(id, surface.clone());

                if let Some(surface) = state.surface_mut(&surface) {
                    // Some clients send both protocols for the same surface.
                    // Only the active owner can stage or release the effect.
                    surface.blur.claim_kde(blur.id(), || kde_region(None));
                }
            }
            kde_manager::Request::Unset { surface } => {
                crate::handlers::pending::mark(state, &surface);

                if let Some(surface) = state.surface_mut(&surface) {
                    surface.blur.unset_kde();
                }
            }
        }
    }
);

requests!(
    kde_effect::OrgKdeKwinBlur,
    wl_surface::WlSurface,
    |state, object, request, data, _init| {
        let Some(surface) = state.surface_mut(data) else {
            return;
        };

        let Some(staged) = surface.blur.kde_staged_mut(&object.id()) else {
            return;
        };

        match request {
            kde_effect::Request::SetRegion { region } => {
                *staged = Some(kde_region(region));
            }
            kde_effect::Request::Commit => {
                if let Some(region) = staged.take() {
                    surface.blur.pending = Some(region);
                }
            }
            kde_effect::Request::Release => surface.blur.unset_kde(),
        }
    }
);
