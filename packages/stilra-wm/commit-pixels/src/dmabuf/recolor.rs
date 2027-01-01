//! What the renderer samples or copies follows a surface's colour and capture
//! state.

use crate::dmabuf::lease::DmabufLeaseStateOps as _;
use crate::lazy_leave::LazyLeaveStateOps;
use stilra_color::ColorDescription;
use wayland_server::Resource;
use wm_buffer::dmabuf::Image;
use wm_commit::color::ColorSurfaceOps as _;
use wm_commit_dmabuf::sampled_mode::ImportsPlacement;
use wm_commit_dmabuf::sampled_mode::sampling;
use wm_commit_intake::sampled::samples_current;
use wm_core_api::layout::Rect;
use wm_state::State;

/// Repaint an unchanged attachment under its new color description.
pub fn refresh_color(state: &mut State, index: usize) {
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
pub fn restore_color_pixels(state: &mut State) {
    for index in 0..state.surfaces.len() {
        if *state.surfaces[index].current_color() != ColorDescription::default() {
            refresh_color(state, index);
        }
    }
}

/// Starts an async copy for a capture of an attachment already sampled by Vulkan.
pub fn capture_pixels(state: &mut State, index: usize) {
    // A textured-only surface keeps no pixels for the capture to read.
    state.materialize_pixels(index, wm_ops_base::profile::storage::Read::Capture);
    let surface = &state.surfaces[index];

    if samples_current(&state.render.gpu, surface)
        && let Some(buffer) = surface.dma.current.clone()
    {
        state.import_lease(index, &buffer);
    }
}
