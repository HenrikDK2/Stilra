//! The overview chrome and the workspace thumbnail layer behind it.
use super::CHROME_TEXTURE;
use crate::hdr_scene;
use crate::lazy;
use crate::scene;
use std::io::Result;
use stilra_sys_vulkan_canvas::{LayerImage, Paint, Uploads};
use wm_core_api::layout::Rect;
use wm_gpu::area;
use wm_gpu::visible;
use wm_gpu_model::overview::PreviewLayout;
use wm_state::State;
use wm_state::picture::Placement;
use wm_window::overview::scene::Scene;

const PREVIEWS: u32 = 2;

pub fn draw(
    state: &State,
    desktop: &Scene<'_>,
    uploads: &mut Uploads<'_>,
    rect: Rect,
    preview_cache: Option<&mut Option<PreviewLayout>>,
) -> Result<LayerImage> {
    let mut layout = PreviewLayout::default();
    for (slot, preview) in layout.iter_mut().zip(desktop.previews()) {
        *slot = Some(preview);
    }

    let previews = match preview_cache {
        Some(cache) => {
            let kept = (*cache == Some(layout))
                .then(|| uploads.kept_layer(PREVIEWS, area(rect)))
                .flatten();
            if let Some(kept) = kept {
                kept
            } else {
                let fresh = paint_previews(state, desktop, uploads, rect, &layout)?;
                uploads.keep_layer(PREVIEWS, &fresh);
                *cache = Some(layout);
                fresh
            }
        }
        None => paint_previews(state, desktop, uploads, rect, &layout)?,
    };

    let mut layer = uploads.layer(area(rect))?;
    layer.overwrite(area(rect), [0.0; 4])?;
    layer.blit(CHROME_TEXTURE, area(rect), area(rect), 1.0)?;

    layer.layer_image(&previews, area(rect), 1.)?;
    let cards = layer.finish();
    uploads.recycle_layer(previews);
    Ok(cards)
}

fn paint_previews(
    state: &State,
    desktop: &Scene<'_>,
    uploads: &mut Uploads<'_>,
    rect: Rect,
    layout: &PreviewLayout,
) -> Result<LayerImage> {
    let mut layer = uploads.layer(area(rect))?;
    layer.overwrite(area(rect), [0.; 4])?;
    for &(workspace, clip) in layout.iter().flatten() {
        paint_workspace(state, desktop, &mut layer, workspace, clip)?;
    }
    Ok(layer.finish())
}

pub fn paint_workspace(
    state: &State,
    desktop: &Scene<'_>,
    frame: &mut Paint<'_>,
    workspace: usize,
    bounds: Rect,
) -> Result<()> {
    let bg = scene::background(desktop.desktop.background);
    let bg = match frame.hdr_scene_params() {
        Some(params) => params.sdr_rgba_to_hdr(bg),
        None => bg,
    };
    frame.overwrite(area(bounds), bg)?;
    desktop.draw(workspace, bounds, |surface, picture, visual| {
        let place = Placement::animated(&picture, visual);
        let clip = visual.visible();
        let opacity = place.opacity * (picture.multiplier as f32 / u32::MAX as f32);
        scene::border(frame, place.outline, clip, place.border)?;

        if desktop.effects && surface.material.force_opaque {
            let content = place.content.clip(clip);

            if visible(content) {
                frame.fill(area(content), [0.0, 0.0, 0.0, 1.0])?;
            }
        }

        if let Some(color) = picture.solid {
            scene::solid(frame, &place, clip, color, opacity)
        } else if surface.image.w > 0 && surface.image.h > 0 {
            if frame.hdr_scene_params().is_some()
                && hdr_scene::draw_native_surface(state, frame, surface, &place, clip, opacity)?
            {
                return Ok(());
            }

            if !lazy::shadowless(surface) {
                scene::blit(frame, surface.id, &place, clip, opacity)?;
            }

            Ok(())
        } else {
            Ok(())
        }
    })
}
