//! `wp_viewporter`: per-surface source crop and destination size, and
//! `wp_fractional_scale_manager_v1`: the preferred scale for each surface.
//! Both only record state; `crate::scale::surface` turns it into a placement.

use crate::handlers::*;
use crate::scale::surface::{Geometry, Placement, WHOLE_BUFFER};
use crate::state::{PixelStorage, Surface};
use wayland_protocols::wp::fractional_scale::v1::server::{
    wp_fractional_scale_manager_v1 as fractional_manager, wp_fractional_scale_v1 as fractional,
};

use wayland_protocols::wp::viewporter::server::{wp_viewport, wp_viewporter};
use wm_core::layout::Rect;

/// Scale-related surface state: pending and committed geometry, and the
/// protocol objects bound to the surface.
#[derive(Default)]
pub struct SurfaceScale {
    pub pending: Geometry,
    pub current: Geometry,
    pub(super) viewport_damage: Option<Rect>,
    pub viewport: Option<wp_viewport::WpViewport>,
    pub fractional: Option<fractional::WpFractionalScaleV1>,
    /// This commit's buffer is resampled, so importers must copy it.
    pub resample: bool,
    /// Placement of the shown image when it is resampled.
    pub placement: Option<Placement>,
    /// While resampled: the buffer-size image importers update. While
    /// importing: the physical image, swapped back in afterwards.
    /// For a full-width 1:1 crop, only the buffer dimensions are parked.
    /// Surface pixels still own all rows and expose the visible range.
    pub other: Option<Box<Swapped>>,
    /// With native Vulkan sampling, `other` holds the upload and CPU readers
    /// share a physical copy built on demand for the current commit.
    pub gpu_pixels: Option<std::cell::OnceCell<PixelStorage>>,
    /// GPU downscale of a native-scaled image into a physical-size texture.
    pub downscale: crate::state::Downscale,
}

/// Image parked by the swap between buffer-size and physical pixels.
pub struct Swapped {
    pub pixels: PixelStorage,
    pub width: i32,
    pub height: i32,
}

impl SurfaceScale {
    /// Applies pending geometry on commit; returns whether it changed.
    pub fn commit(&mut self) -> bool {
        let changed = self.pending != self.current;
        self.current = self.pending;

        changed
    }
}

impl Surface {
    /// Resolve viewport damage against the buffer and geometry of this commit.
    pub(super) fn commit_viewport_damage(&mut self) {
        let geometry = self.scaling.pending;
        let damage = self.scaling.viewport_damage.take();
        self.trace.viewport_damage = None;
        let changed = geometry != self.scaling.current;

        if let Some(damage) = damage {
            let raw = damage;
            let cached = self.sub.as_ref().map(|sub| &sub.buffer);
            let buffer = self.staged.buffer.or_cached(cached).as_set();

            let size = match buffer {
                Some(buffer) => buffer
                    .data::<wm_buffer::shm::Buffer>()
                    .map(|buffer| (buffer.w, buffer.h))
                    .or_else(|| {
                        buffer
                            .data::<wm_buffer::dmabuf::Image>()
                            .map(|image| (image.width, image.height))
                    }),
                None => Some(
                    self.scaling
                        .other
                        .as_ref()
                        .map_or((self.image.w, self.image.h), |image| {
                            (image.width, image.height)
                        }),
                ),
            };

            let before = u64::from(raw.w.max(0) as u32) * u64::from(raw.h.max(0) as u32);

            if !changed
                && let Some(damage) = size.and_then(|size| geometry.viewport_damage(damage, size))
            {
                self.trace.viewport_damage = Some((before, damage));
                self.damage.add(damage);
                return;
            }

            // Why the whole buffer is uploaded instead of the mapped damage.
            let reason = if changed {
                1
            } else if size.is_none() {
                2
            } else {
                3
            };
            crate::profile::surfaces::viewport_fallback(self.id, reason, before);
        } else if !changed || self.damage.is_empty() {
            return;
        }

        self.damage.add(WHOLE_BUFFER);
    }
}

pub fn register(display: &DisplayHandle) {
    display.create_global::<State, wp_viewporter::WpViewporter, _>(1, ());

    display.create_global::<State, fractional_manager::WpFractionalScaleManagerV1, _>(1, ());
}

global!(wp_viewporter::WpViewporter);
global!(fractional_manager::WpFractionalScaleManagerV1);

requests!(
    wp_viewporter::WpViewporter,
    (),
    |state, viewporter, req, _data, init| {
        let wp_viewporter::Request::GetViewport { id, surface } = req else {
            return;
        };

        let object = init.init(id, surface.clone());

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
    wl_surface::WlSurface,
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
                } else if width.max(height) > crate::scale::surface::MAX_DESTINATION {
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
    (),
    |state, manager, req, _data, init| {
        let fractional_manager::Request::GetFractionalScale { id, surface } = req else {
            return;
        };

        let object = init.init(id, surface.clone());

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
    wl_surface::WlSurface,
    |state, _object, req, resource, _init| {
        if let fractional::Request::Destroy = req
            && let Some(surface) = state.surface_mut(resource)
        {
            surface.scaling.fractional = None;
        }
    }
);
