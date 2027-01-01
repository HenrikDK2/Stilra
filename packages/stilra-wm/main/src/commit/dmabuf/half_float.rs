//! Half-float buffers, whose pixels readers get from the renderer's PQ copy.
use crate::commit::color::ColorSurfaceOps as _;
use crate::state::{State, Surface};
use std::sync::LazyLock;
use stilra_color::Transfer;
use stilra_color::{ColorDescription, Primaries};
use wayland_server::{Resource, protocol::wl_buffer::WlBuffer};
use wm_buffer::dmabuf::Image;
use wm_commit_intake::sampled::{adopt, adopt_on, samples_current};
use wm_gpu_model::dmabuf::Sampling;
use wm_state::GpuRenderer as Renderer;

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

/// A reader needs the pixels of the half-float buffer `state.surfaces[index]`
/// shows. The renderer reads it back on its next frame; without a renderer
/// that samples it the surface keeps its placeholder until one does.
pub(crate) fn read_half_float(state: &mut State, index: usize) {
    let Some(buffer) = state.surfaces[index].dma.current.clone() else {
        return;
    };

    if !samples_current(&state.render.gpu, &state.surfaces[index]) && !adopt(state, index, &buffer)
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

/// Schedules a fresh PQ readback for a landed relative half-float surface after output white changed.
pub(crate) fn reread_half_float(state: &mut State, index: usize) -> bool {
    reread_half_float_on(state, None, index)
}

/// Schedules a fresh PQ readback using an externally borrowed renderer when `state.render.gpu` is taken.
pub(crate) fn reread_half_float_on(
    state: &mut State,
    gpu: Option<&mut Renderer>,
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

pub(crate) static PQ_COPY: LazyLock<ColorDescription> = LazyLock::new(|| {
    let mut pq = ColorDescription {
        primaries: Primaries::Bt2020,
        transfer: Transfer::Pq,
        ..ColorDescription::default()
    };
    pq.luminance.max = 10000.;
    pq
});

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
