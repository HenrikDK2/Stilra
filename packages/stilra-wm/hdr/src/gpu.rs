//! HDR images of dma-bufs the Vulkan renderer converts in place
//! (`gpu::dmabuf::Sampling::Convert`). They hold no native pixels: `plan`
//! still picks their path, the renderer draws their SDR shadow and their
//! output-space image from the buffer itself, and readers that need pixels
//! read the buffer back first (`recolor::capture_pixels`).
use wm_commit_dmabuf::renderer_damage::GpuDamageRenderer;
use wm_render::views::frame::ViewsFrameState as _;
use wm_scene::pixels::hdr_content;
use wm_state::State;

/// Re-schedules stale landed relative half-float PQ readbacks visible on the active view.
pub fn reread_stale_half_floats(
    state: &mut State,
    mut reread: impl FnMut(&mut State, usize) -> bool,
) {
    let drawn = state.drawn_area();
    let several = state.views.several();
    let mut pending = Vec::new();
    for (index, surface) in state.surfaces.iter().enumerate() {
        let Some(place) = wm_state::picture::Placement::of(surface) else {
            continue;
        };
        if several && place.image.clip(place.content).clip(drawn).is_empty() {
            continue;
        }
        let Some(image) = surface.image.hdr.as_deref() else {
            continue;
        };

        if !image.is_gpu()
            && image.read_white_mismatch(wm_scene::pixels::shadow_white(state, surface))
        {
            pending.push(index);
        }
    }

    for index in pending {
        reread(state, index);
    }
}

/// Marks cached CPU HDR shadows stale after an output reference-white or HDR mode change,
/// drops cached filtered backdrops, and re-schedules stale relative half-float PQ readbacks.
pub fn invalidate_shadows(state: &mut State) {
    if let Some(gpu) = &mut state.render.gpu {
        gpu.clear_blur_caches();
    }

    for surface in &mut state.surfaces {
        if let Some(image) = surface.image.hdr.as_deref_mut()
            && hdr_content(&image.source)
        {
            image.stale = true;
        }
    }

    reread_stale_half_floats(
        state,
        wm_commit_pixels::dmabuf::half_float::reread_half_float,
    );
}
