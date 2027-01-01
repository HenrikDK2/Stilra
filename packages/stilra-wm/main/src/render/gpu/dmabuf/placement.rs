//! Which placements the renderer draws a sampled buffer at.
use super::{Imports, Sampling, shadow};
use crate::gpu::Renderer;
use crate::scale::surface::Placement;
use crate::state::Surface;
use wayland_server::{Resource, protocol::wl_buffer::WlBuffer};
use wm_buffer::dmabuf::Image;

pub(in crate::render::gpu) trait ImportsPlacement {
    /// Whether the imported `buffer` can be drawn in `mode` as `placement` (none: 1:1).
    /// Conversion samples the buffer itself, so an eight-bit one needs a device that filters
    /// it to be scaled as the CPU path does. Ten-bit ones are not filtered.
    fn places(
        &self,
        buffer: (&WlBuffer, &Image),
        mode: Sampling,
        placement: Option<Placement>,
    ) -> bool;
    /// Whether surface `id`, whose sampled `buffer` stays, can be drawn as `placement`.
    fn keeps(&self, id: u32, buffer: (&WlBuffer, &Image), placement: Placement) -> bool;
}

impl ImportsPlacement for Imports {
    fn places(
        &self,
        (buffer, image): (&WlBuffer, &Image),
        mode: Sampling,
        placement: Option<Placement>,
    ) -> bool {
        placement.is_none_or(|placement| {
            shadow::places(mode, image, placement)
                && (mode != Sampling::Convert
                    || image.ten_bit()
                    || placement.physical == (placement.crop.2, placement.crop.3)
                    || matches!(self.buffers.get(buffer),
                        Some((Some(texture), _)) if texture.filters_linear()))
        })
    }

    fn keeps(&self, id: u32, buffer: (&WlBuffer, &Image), placement: Placement) -> bool {
        self.stale
            .get(&id)
            .is_some_and(|&mode| self.places(buffer, mode, Some(placement)))
    }
}

/// Whether the renderer can keep sampling the buffer `surface` shows as `placement`.
pub(crate) fn keeps_sampling(
    gpu: &Option<Renderer>,
    surface: &Surface,
    buffer: &WlBuffer,
    placement: Placement,
) -> bool {
    let (Some(gpu), Some(image)) = (gpu, buffer.data::<Image>()) else {
        return false;
    };

    gpu.imports.keeps(surface.id, (buffer, image), placement)
}
