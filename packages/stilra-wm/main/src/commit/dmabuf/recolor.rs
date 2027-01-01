//! What the renderer samples or copies follows a surface's colour and capture
//! state.

use crate::commit::color::ColorSurfaceOps as _;
use crate::commit::dmabuf::lease::DmabufLeaseStateOps as _;
use crate::commit::dmabuf::sampled::samples_current;
use crate::commit::lazy_leave::LazyLeaveStateOps;
use crate::state::State;
use stilra_color::ColorDescription;
use wayland_server::Resource;
use wm_buffer::dmabuf::Image;
use wm_commit_dmabuf::sampled_mode::ImportsPlacement;
#[cfg(feature = "unit-tests")]
use wm_commit_dmabuf::sampled_mode::decide;
use wm_commit_dmabuf::sampled_mode::sampling;
use wm_core::layout::Rect;
#[cfg(feature = "unit-tests")]
use wm_gpu_model::dmabuf::Sampling;

/// Repaint an unchanged attachment under its new color description.
pub(crate) fn refresh_color(state: &mut State, index: usize) {
    let surface = &mut state.surfaces[index];

    if !samples_current(&state.render.gpu, surface) {
        return;
    }

    let Some(buffer) = surface.dma.current.as_ref() else {
        return;
    };

    let image = buffer.data::<Image>().expect("sampled dma-buf data");
    surface
        .damage
        .add(Rect::new(0, 0, surface.image.w, surface.image.h));

    let adjust = !surface.captured && state.render.output_color.is_none();

    let placement = surface.scaling.placement;
    let mode = sampling(image, surface.current_color(), adjust).filter(|&mode| {
        let gpu = state.render.gpu.as_ref();
        gpu.is_some_and(|gpu| gpu.imports.places((buffer, image), mode, placement))
    });

    if let Some(mode) = mode {
        state
            .render
            .gpu
            .as_mut()
            .expect("sampled dma-buf renderer")
            .imports
            .stale
            .insert(surface.id, mode);
    } else {
        let buffer = buffer.clone();
        state.import_lease(index, &buffer);
    }
}

/// HDR output preserves the existing native-color and linear alpha blend paths.
pub(crate) fn restore_color_pixels(state: &mut State) {
    for index in 0..state.surfaces.len() {
        if *state.surfaces[index].current_color() != ColorDescription::default() {
            refresh_color(state, index);
        }
    }
}

/// Starts an async copy for a capture of an attachment already sampled by Vulkan.
pub(crate) fn capture_pixels(state: &mut State, index: usize) {
    // A textured-only surface keeps no pixels for the capture to read.
    state.materialize_pixels(index, crate::profile::storage::Read::Capture);
    let surface = &state.surfaces[index];

    if samples_current(&state.render.gpu, surface)
        && let Some(buffer) = surface.dma.current.clone()
    {
        state.import_lease(index, &buffer);
    }
}

#[cfg(feature = "unit-tests")]
mod tests {
    use super::*;

    #[stilra_unit::test]
    fn half_float_is_always_converted_never_scaled() {
        let sdr = ColorDescription::default();

        for format in [b"AB4H", b"XB4H"] {
            assert_eq!(decide(format, false, &sdr, true), Some(Sampling::Convert));
            let scrgb = ColorDescription::scrgb();
            assert_eq!(
                decide(format, false, &scrgb, false),
                Some(Sampling::Convert)
            );
        }
    }
}
