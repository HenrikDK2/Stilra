use super::{Rect, State, Surface};
use crate::commit::dmabuf::sampled::surface::SampledSurfaceOps as _;
use crate::render::popup_place::PopupPlaceState as _;
use crate::{render::corner_key::detect_corners, scale::resample::Source};
use wm_buffer::shm::Buffer;

/// Behaviour of [`State`] for this module.
pub(crate) trait RenderOutlineState: Sized {
    /// Detects the committed image's rounded corners; `buffer` is the commit's shm buffer.
    fn update_outline_corners(&mut self, index: usize, buffer: Option<&Buffer>);
}

impl RenderOutlineState for State {
    /// Detects the committed image's rounded corners; `buffer` is the commit's shm buffer.
    fn update_outline_corners(&mut self, index: usize, buffer: Option<&Buffer>) {
        let corners = detect_corners(self, index, buffer);
        let surface = &mut self.surfaces[index];
        let changed = corners != surface.decoration.corners;

        if changed {
            surface.decoration.corners = corners;

            if let Some(rect) = surface.rect {
                self.dirty.add(rect);
            }
        }

        if surface.popups.xdg.is_some() && surface.mapped {
            let content = surface.content();
            let geometry = surface.geometry_rect();

            if changed || (corners.rounded() && (content.w, content.h) != (geometry.w, geometry.h))
            {
                self.position_popups();
            }
        }
    }
}
pub(crate) use wm_surface_model::look::Corners;

/// The committed geometry and how far in from each corner detection probes, or
/// None when the surface shows no detected corners.
pub(super) fn corner_probe_area(surface: &Surface) -> Option<(Rect, i32)> {
    if !surface.image.alpha
        || surface.material.force_opaque
        || surface.dma.current.is_some()
        || surface.held.is_some()
        || (surface.window.toplevel.is_none()
            && surface.x.window.is_none()
            && surface.popups.xdg.is_none())
    {
        return None;
    }

    let geometry = surface.geometry_rect();
    let limit = (geometry.w.min(geometry.h) / 2 - 1).min(surface.scale.to_physical(36));

    (limit >= 4).then_some((geometry, limit))
}

pub(super) fn corners_from_surface(surface: &Surface) -> Corners {
    let Some((geometry, limit)) = corner_probe_area(surface) else {
        return Corners::default();
    };

    let pixels = surface.image.pixels.as_chunks::<4>().0;
    // Vulkan can keep the SHM image unscaled and sample it during composition.
    let native = surface
        .native_scaled_image()
        .zip(surface.scaling.placement.as_ref())
        .map(|(image, placement)| {
            let source = Source {
                pixels: &image.pixels,
                width: image.width,
                height: image.height,
                ten_bit: false,
            };

            (source, placement)
        });

    Corners::detect(geometry, limit, |column, row| {
        if let Some((source, placement)) = &native {
            return source.sample(placement, (column, row))[3];
        }

        let (row, column) = (row as usize, column as usize);
        surface
            .image
            .solid_rows
            .get(row)
            .copied()
            .flatten()
            .or_else(|| pixels.get(row * surface.image.w as usize + column).copied())
            .map_or(0, |pixel| pixel[3])
    })
}
pub(crate) use wm_state::Outline;
