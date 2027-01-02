use crate::user_data::Data;
// Blur region requests become surface state on commit.
use crate::region::RegionData;
use wayland_server::protocol::{wl_region, wl_surface};
use wayland_server::{DisplayHandle, Resource};
use wm_core_api::layout::Rect;
use wm_scene::effects::Region;
use wm_state::State;

use stilra_protocols::server::blur as kde;

use kde::{org_kde_kwin_blur as kde_effect, org_kde_kwin_blur_manager as kde_manager};
use wayland_protocols::ext::background_effect::v1::server::{
    ext_background_effect_manager_v1 as manager, ext_background_effect_surface_v1 as effect,
};

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, manager::ExtBackgroundEffectManagerV1, _>(1, Data(()));
    display.create_global::<State, kde_manager::OrgKdeKwinBlurManager, _>(1, Data(()));
}

global!(manager::ExtBackgroundEffectManagerV1, |_state, object| {
    object.capabilities(manager::Capability::Blur);
});

surface_extension!(
    manager::ExtBackgroundEffectManagerV1,
    GetBackgroundEffect,
    |surface| surface.material.blur.claim_ext(),
    manager::Error::BackgroundEffectExists,
    "surface already has a background effect object",
);

requests!(
    effect::ExtBackgroundEffectSurfaceV1,
    Data<wl_surface::WlSurface>,
    |state, object, req, resource, _init| {
        let Some(surface) = state.surface_mut(resource).filter(|_| resource.is_alive()) else {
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
                surface.material.blur.pending = Some(snapshot(region).unwrap_or_default());
            }
            effect::Request::Destroy => surface.material.blur.release(),
            _ => {}
        }
    }
);

fn snapshot(region: Option<wl_region::WlRegion>) -> Option<Region> {
    region.and_then(|region| {
        region.data::<Data<RegionData>>().map(|data| {
            data.lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone()
        })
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
    Data<()>,
    |state, _object, request, _data, init| {
        match request {
            kde_manager::Request::Create { id, surface } => {
                let blur = init.init(id, Data(surface.clone()));

                if let Some(surface) = state.surface_mut(&surface) {
                    // Some clients send both protocols for the same surface.
                    // Only the active owner can stage or release the effect.
                    surface
                        .material
                        .blur
                        .claim_kde(blur.id(), || kde_region(None));
                }
            }
            kde_manager::Request::Unset { surface } => {
                wm_dispatch_base::pending::mark(state, &surface);

                if let Some(surface) = state.surface_mut(&surface) {
                    surface.material.blur.unset_kde();
                }
            }
            _ => {}
        }
    }
);

requests!(
    kde_effect::OrgKdeKwinBlur,
    Data<wl_surface::WlSurface>,
    |state, object, request, data, _init| {
        let Some(surface) = state.surface_mut(data).filter(|_| data.is_alive()) else {
            return;
        };

        let Some(staged) = surface.material.blur.kde_staged_mut(&object.id()) else {
            return;
        };

        match request {
            kde_effect::Request::SetRegion { region } => {
                *staged = Some(kde_region(region));
            }
            kde_effect::Request::Commit => {
                if let Some(region) = staged.take() {
                    surface.material.blur.pending = Some(region);
                }
            }
            kde_effect::Request::Release => surface.material.blur.unset_kde(),
            _ => {}
        }
    }
);
