//! Capture underlays on Vulkan. The CPU path saves the composed pixels under
//! hidden content just before drawing it (capture/underlay.rs); here each
//! restored piece inside this frame's capture readback is painted, without
//! that content and everything above it, into an offscreen layer that is
//! copied over the readback. `State.frame` then already holds the underlay,
//! so the capture overlay restores from it (`underlay_source`).
use std::io::Result;
use stilra_sys_vulkan_canvas::Uploads;
use wm_core_api::layout::Rect;
use wm_gpu_scene::effects;
use wm_gpu_scene::effects::Backdrops;
use wm_gpu_scene::scene::area;
use wm_gpu_scene::scene::background;
use wm_gpu_scene::scene::draw;
use wm_gpu_scene::scene::visible;
use wm_render::views::frame::ViewsFrameState as _;
use wm_state::State;

/// Patches the capture readback `readback` with the underlay of every restored piece in it.
pub fn patch(
    state: &State,
    uploads: &mut Uploads<'_>,
    backdrops: &Backdrops,
    readback: Option<Rect>,
) -> Result<()> {
    let Some(readback) = readback else {
        return Ok(());
    };

    for piece in &state.capture.exclude.layout.restored {
        let part = piece.rect.clip(readback).clip(state.drawn_area());

        if !visible(part) {
            continue;
        }

        let mut layer = uploads.layer(area(part))?;
        let scene = effects::scene(state);
        layer.fill_sdr(area(part), background(scene.background))?;

        // The banner is drawn after every surface; hidden surfaces have nothing shown above them.
        let lower = scene.ordered().take_while(|surface| surface.id != piece.id);

        for surface in lower {
            draw(state, &mut layer, surface, part, Some(backdrops), true)?;
        }

        let image = layer.finish();
        uploads.patch_capture(image)?;
    }

    Ok(())
}
