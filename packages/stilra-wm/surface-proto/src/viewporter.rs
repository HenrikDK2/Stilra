//! `wp_viewporter` and `wp_fractional_scale_manager_v1`: their requests only record state
//! (`commit/viewport.rs`).
use crate::user_data::Data;
use wayland_protocols::wp::{
    fractional_scale::v1::server::{
        wp_fractional_scale_manager_v1 as fractional_manager, wp_fractional_scale_v1 as fractional,
    },
    viewporter::server::{wp_viewport, wp_viewporter},
};
use wayland_server::protocol::wl_surface;
use wayland_server::{DisplayHandle, Resource};
use wm_state::State;

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, wp_viewporter::WpViewporter, _>(1, Data(()));

    display.create_global::<State, fractional_manager::WpFractionalScaleManagerV1, _>(1, Data(()));
}

global!(wp_viewporter::WpViewporter);

global!(fractional_manager::WpFractionalScaleManagerV1);

requests!(
    wp_viewporter::WpViewporter,
    Data<()>,
    |state, viewporter, req, _data, init| {
        let wp_viewporter::Request::GetViewport { id, surface } = req else {
            return;
        };

        let object = init.init(id, Data(surface.clone()));

        let Some(surface) = state.surface_mut(&surface) else {
            return;
        };

        if surface
            .scaling
            .viewport
            .as_ref()
            .is_some_and(Resource::is_alive)
        {
            viewporter.post_error(
                wp_viewporter::Error::ViewportExists,
                "surface already has a viewport",
            );
            return;
        }

        surface.scaling.viewport = Some(object);
    }
);

requests!(
    wp_viewport::WpViewport,
    Data<wl_surface::WlSurface>,
    |state, viewport, req, resource, _init| {
        let Some(surface) = state.surface_mut(resource).filter(|_| resource.is_alive()) else {
            if !matches!(req, wp_viewport::Request::Destroy) {
                viewport.post_error(wp_viewport::Error::NoSurface, "surface is gone");
            }

            return;
        };

        match req {
            wp_viewport::Request::SetSource {
                x,
                y,
                width,
                height,
            } => {
                let rect = [x, y, width, height];

                if rect.iter().all(|&value| value == -1.) {
                    surface.scaling.pending.source = None;
                } else if x < 0. || y < 0. || width <= 0. || height <= 0. {
                    viewport.post_error(wp_viewport::Error::BadValue, "invalid source rect");
                } else {
                    surface.scaling.pending.source = Some(rect);
                }
            }
            wp_viewport::Request::SetDestination { width, height } => {
                if (width, height) == (-1, -1) {
                    surface.scaling.pending.destination = None;
                } else if width <= 0 || height <= 0 {
                    viewport.post_error(wp_viewport::Error::BadValue, "invalid destination");
                } else if width.max(height) > wm_output::scale::surface::MAX_DESTINATION {
                    viewport.post_error(wp_viewport::Error::BadValue, "destination too large");
                } else {
                    surface.scaling.pending.destination = Some((width, height));
                }
            }
            wp_viewport::Request::Destroy => {
                surface.scaling.viewport = None;
                surface.scaling.pending.source = None;
                surface.scaling.pending.destination = None;
            }
            _ => {}
        }
    }
);

requests!(
    fractional_manager::WpFractionalScaleManagerV1,
    Data<()>,
    |state, manager, req, _data, init| {
        let fractional_manager::Request::GetFractionalScale { id, surface } = req else {
            return;
        };

        let object = init.init(id, Data(surface.clone()));

        let Some(surface) = state.surface_mut(&surface) else {
            return;
        };

        if surface.scaling.fractional.is_some() {
            manager.post_error(
                fractional_manager::Error::FractionalScaleExists,
                "surface already has a fractional scale object",
            );
            return;
        }

        object.preferred_scale(surface.scale.units_120());
        surface.scaling.fractional = Some(object);
    }
);

requests!(
    fractional::WpFractionalScaleV1,
    Data<wl_surface::WlSurface>,
    |state, _object, req, resource, _init| {
        if let fractional::Request::Destroy = req
            && let Some(surface) = state.surface_mut(resource)
        {
            surface.scaling.fractional = None;
        }
    }
);
