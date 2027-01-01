//! Host pixels of half-float dma-bufs. No CPU reader decodes FP16: the frame
//! that samples the buffer renders it into a ten-bit PQ copy
//! (`Uploads::read_pq`), which lands in `surface.pixels` once that frame
//! completes (`State::land_half_float`), described as PQ BT.2020.
use super::{Imports, Sampling, samples_current, shadow};
use crate::render::gpu::dmabuf::GpuDmabufRenderer;
use crate::{
    commit::{
        color::ColorSurfaceOps as _,
        dmabuf::{half::DmabufHalfStateOps as _, yuv::DmabufYuvSurfaceOps as _},
    },
    state::{State, Surface},
};
use std::{
    collections::{HashMap, HashSet},
    io::Result,
    sync::LazyLock,
};
use stilra_color::{ColorDescription, Options, Primaries, Transfer, Transform};
use stilra_sys_vulkan::{shaders, vk::Uploads};
use wayland_server::{Resource, protocol::wl_buffer::WlBuffer};
use wm_buffer::dmabuf::Image;

#[cfg(feature = "unit-tests")]
mod tests;

static PQ_COPY: LazyLock<ColorDescription> = LazyLock::new(|| {
    let mut pq = ColorDescription {
        primaries: Primaries::Bt2020,
        transfer: Transfer::Pq,
        ..ColorDescription::default()
    };
    pq.luminance.max = 10000.;
    pq
});

/// What the PQ copy holds: absolute light as BT.2020 PQ codes.
pub(super) fn pq_copy() -> &'static ColorDescription {
    &PQ_COPY
}

/// BT.2020 PQ copy description anchoring relative sources (scRGB) to `white` cd/m².
pub(super) fn pq_copy_at(white: f32) -> ColorDescription {
    let mut pq = *pq_copy();
    pq.luminance.reference_white = crate::render::hdr_surface::sdr_description(white)
        .luminance
        .reference_white;
    pq
}

/// What `surface.pixels` hold: the PQ copy of a half-float buffer
/// (`State::land_half_float`), otherwise the current description.
pub(crate) fn pixels_color(surface: &Surface) -> &ColorDescription {
    let half_float = surface
        .dma
        .current
        .as_ref()
        .and_then(|buffer| buffer.data::<Image>());

    if surface.x.client.is_none() && half_float.is_some_and(Image::half_float) {
        &PQ_COPY
    } else {
        surface.current_color()
    }
}

/// Surfaces whose next frame reads their buffer back, and the reads recorded.
#[derive(Default)]
pub(super) struct Reads {
    wanted: HashSet<u32>,
    recorded: HashMap<u32, (WlBuffer, f32)>,
}

impl Reads {
    pub(super) fn forget(&mut self, id: u32) {
        self.wanted.remove(&id);
        self.recorded.remove(&id);
    }
}

/// Whether `surface` shows a half-float buffer whose PQ readback anchors relative white.
pub(crate) fn relative_half_float(surface: &Surface) -> bool {
    surface.x.client.is_none()
        && surface
            .dma
            .current
            .as_ref()
            .and_then(|buffer| buffer.data::<Image>())
            .is_some_and(Image::half_float)
        && matches!(
            surface.current_color().transfer,
            Transfer::Linear | Transfer::Gamma22 | Transfer::Srgb
        )
}

impl Imports {
    /// Records the PQ copy of `surface`, whose buffer this frame binds under
    /// its native texture, when a reader asked for it.
    pub(super) fn record_read(
        &mut self,
        uploads: &mut Uploads<'_>,
        surface: &Surface,
        white: f32,
    ) -> Result<()> {
        if self.stale.get(&surface.id) != Some(&Sampling::Convert)
            || !self.reads.wanted.remove(&surface.id)
        {
            return Ok(());
        }

        let Some(buffer) = surface.dma.current.clone() else {
            return Ok(());
        };

        let white = crate::render::hdr_surface::sdr_description(white)
            .luminance
            .reference_white;
        let color = read_color(&shadow::source(surface), surface.image.alpha, white);
        let native = super::super::hdr::native_texture(surface.id);
        // Readers resample the copy as they would the buffer, which may be shown scaled.
        let Some(size) = buffer
            .data::<Image>()
            .map(|image| (image.width as u32, image.height as u32))
        else {
            return Ok(());
        };
        uploads.read_pq((native, surface.id), size, &color)?;
        self.reads.recorded.insert(surface.id, (buffer, white));

        Ok(())
    }
}

/// Push constants rendering a buffer of description `source` into its PQ copy.
fn read_color(source: &ColorDescription, alpha: bool, white: f32) -> shaders::Color {
    let dst = if matches!(
        source.transfer,
        Transfer::Linear | Transfer::Gamma22 | Transfer::Srgb
    ) {
        pq_copy_at(white)
    } else {
        *pq_copy()
    };

    let transform = Transform::from_surface(source, &dst, Options::default());
    super::super::hdr::shader(&transform, !alpha)
}

/// A reader needs the pixels of the half-float buffer `state.surfaces[index]`
/// shows. The renderer reads it back on its next frame; without a renderer
/// that samples it the surface keeps its placeholder until one does.
pub(crate) fn read_half_float(state: &mut State, index: usize) {
    let Some(buffer) = state.surfaces[index].dma.current.clone() else {
        return;
    };

    if !samples_current(&state.render.gpu, &state.surfaces[index])
        && !super::adopt(state, index, &buffer)
    {
        return;
    }

    let surface = &state.surfaces[index];
    let id = surface.id;
    let area = surface
        .visual
        .map(crate::animation::Visual::visible)
        .or(surface.rect);

    if let Some(gpu) = state.render.gpu.as_mut() {
        gpu.imports.reads.wanted.insert(id);
    }

    // The read rides on a frame that binds the buffer.
    if let Some(area) = area {
        state.dirty.add(area);
    }
}

/// Adopts `buffer` into `gpu` for in-place sampling on `surface`.
pub(super) fn adopt_on(
    gpu: &mut super::Renderer,
    surface: &mut Surface,
    adjust: bool,
    buffer: &WlBuffer,
) -> bool {
    let Some(image) = buffer.data::<Image>().filter(|image| image.map.is_none()) else {
        return false;
    };

    if surface.scaling.resample || (surface.captured && !image.half_float()) {
        return false;
    }

    let Some(mode) = super::sampling(image, surface.current_color(), adjust) else {
        return false;
    };

    let key = surface.current_key(image);
    let (width, height) = gpu.core.canvas.size();
    let adopted = image.width as u32 <= width
        && image.height as u32 <= height
        && surface
            .scaling
            .placement
            .is_none_or(|placement| shadow::places(mode, image, placement))
        && gpu.import(buffer, image, surface.id, key)
        && gpu
            .imports
            .places((buffer, image), mode, surface.scaling.placement);

    if adopted {
        gpu.imports.stale_pixels(surface, mode);
    }

    adopted
}

/// Schedules a fresh PQ readback for a landed relative half-float surface after output white changed.
pub(crate) fn reread_half_float(state: &mut State, index: usize) -> bool {
    reread_half_float_on(state, None, index)
}

/// Schedules a fresh PQ readback using an externally borrowed renderer when `state.render.gpu` is taken.
pub(crate) fn reread_half_float_on(
    state: &mut State,
    gpu: Option<&mut super::Renderer>,
    index: usize,
) -> bool {
    reread_half_float_with(state, index, |state, index, buffer| {
        let adjust = state.render.output_color.is_none();
        let surface = &mut state.surfaces[index];
        let Some(gpu) = gpu.or(state.render.gpu.as_mut()) else {
            return false;
        };

        let id = surface.id;
        let sampled = gpu.imports.stale.contains_key(&id) || adopt_on(gpu, surface, adjust, buffer);

        if sampled {
            gpu.imports.reads.wanted.insert(id);
        }

        sampled && gpu.imports.stale.get(&id) == Some(&Sampling::Convert)
    })
}

pub(crate) fn reread_half_float_with(
    state: &mut State,
    index: usize,
    adopt: impl FnOnce(&mut State, usize, &WlBuffer) -> bool,
) -> bool {
    let Some(buffer) = state.surfaces[index].dma.current.clone() else {
        return false;
    };

    if !buffer.data::<Image>().is_some_and(Image::half_float) {
        return false;
    }

    if !adopt(state, index, &buffer) {
        return false;
    }

    let surface = &state.surfaces[index];
    if let Some(area) = surface
        .visual
        .map(crate::animation::Visual::visible)
        .or(surface.rect)
    {
        state.dirty.add(area);
    }

    crate::render::hdr_surface::mark_gpu_sampled(state, index, true);
    true
}

/// Lands the reads of the frame that just completed; one not yet readable
/// waits for the next frame that binds its buffer.
pub(crate) fn land_reads(state: &mut State) {
    let Some(gpu) = state.render.gpu.as_mut() else {
        return;
    };

    if gpu.imports.reads.recorded.is_empty() {
        return;
    }

    let recorded: Vec<_> = gpu.imports.reads.recorded.drain().collect();

    for (id, (buffer, white)) in recorded {
        let gpu = state.render.gpu.as_mut().expect("renderer landing reads");

        let pixels = match gpu.core.canvas.take_pq(id) {
            Ok(Some(pixels)) => pixels.to_vec(),
            Ok(None) => {
                gpu.imports.reads.wanted.insert(id);
                continue;
            }
            Err(_) => continue,
        };

        let index = state.surfaces.iter().position(|surface| surface.id == id);
        let half_float = buffer.data::<Image>().is_some_and(Image::half_float);

        if let Some(index) = index.filter(|_| half_float) {
            state.land_half_float(index, &buffer, &pixels, white);
        }
    }
}
