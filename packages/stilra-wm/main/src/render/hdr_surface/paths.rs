//! How each HDR image reaches the frame: as it is, over the scene, or as its SDR copy.
use super::{Shadow, hdr_content, mirror};
use crate::{
    effects::Scene,
    render::{image_rect, visibility},
    state::State,
    trace::Event,
};
use wm_core::layout::Rect;

pub(crate) fn plan(state: &mut State) {
    if !state.hdr.active || state.dirty.is_empty() {
        return;
    }

    let scene = Scene {
        surfaces: &state.surfaces,
        model: &state.model,
        bounds: state.bounds(),
        background: state.desktop_pixel(),
    };

    let mut active = false;
    let drawn = state.drawn_area();
    let several = state.views.several();

    // Resolve upper paths first so lower HDR images can feed HDR overlays.
    for i in (0..scene.ordered().count()).rev() {
        let surface = scene.ordered().nth(i).unwrap();
        let Some(h) = &surface.image.hdr else {
            continue;
        };

        if surface.rect.is_none() || !hdr_content(&h.source) {
            continue;
        }

        active = true;
        let area = image_rect(surface).clip(scene.bounds);

        // The monitor that shows it decides.
        if several && area.clip(drawn).is_empty() {
            continue;
        }

        let intersects = |r: Rect| {
            let a = area.clip(r);
            a.w > 0 && a.h > 0
        };

        // Keep the native image under SDR popups. The main scene accumulates
        // their premultiplied pixels over transparent black at this depth.
        let opaque = visibility::opaque_image(surface, area);
        let mut coverage = h.coverage.borrow_mut();
        coverage.clear();
        let mut fits = true;
        let mut above = Rect::default();
        let mut include = |overlap: Rect| {
            if !overlap.is_empty() {
                above = above.union(overlap);
                fits = fits && (opaque || coverage.cut(area, overlap));
            }
        };
        let mut filtered = false;
        for upper in scene.ordered().skip(i + 1) {
            let Some(tile) = upper.visual.map(|v| v.tile).or(upper.rect) else {
                continue;
            };
            let overlap = tile.clip(area);
            if overlap.is_empty() || state.overlay_shows(upper.id) {
                continue;
            }
            let backdrop = state.render.effects_enabled
                && (upper.material.effects.blur > 0 || upper.material.effects.frost > 0);
            if upper.image.solid_pixel == Some([0; 4])
                && !upper.decoration.border
                && !backdrop
                && !(state.render.effects_enabled && upper.material.force_opaque)
            {
                continue;
            }
            if image_rect(upper).clip(overlap) == overlap
                && upper
                    .image
                    .hdr
                    .as_deref()
                    .and_then(super::Image::output_path)
                    .is_some()
            {
                continue;
            }
            include(overlap);
            filtered |= backdrop;
        }
        if let Some(banner) = &state.overlays.banner {
            include(banner.rect.clip(area));
        }
        if let Some(flash) = state.bell_flash_rect() {
            include(flash.clip(area));
        }
        // Closing snapshots follow normal windows in scene::paint_rects.
        if surface.order.layer <= 0 {
            for visual in state
                .render
                .anim
                .ghosts
                .iter()
                .filter_map(|ghost| ghost.drawn)
            {
                include(visual.tile.clip(area));
            }
            if surface.order.root.is_none()
                && let Some(preview) = state.tile_preview_bounds()
            {
                include(preview.clip(area));
            }
        }
        let effects_below = state.render.effects_enabled
            && scene.ordered().take_while(|w| w.id != surface.id).any(|w| {
                w.rect.is_some_and(intersects)
                    && (w.material.effects.blur > 0 || w.material.effects.frost > 0)
            });
        // One across several monitors takes the path all of them have.
        let direct = fits
            && state.render.output_color.is_some()
            && area.clip(drawn) == area
            && !state.render.anim.scene_overlay()
            && (!state.mixed_hdr()
                || state
                    .outputs
                    .iter()
                    .any(|output| output.hdr && area.clip(output.canvas) == area))
            && !effects_below
            && surface.full_opacity()
            && surface.material.effects.blur == 0
            && surface.material.effects.frost == 0
            && !state.veil_active()
            && !state.capture.covers(area);
        let over = direct && !opaque;
        let copy = direct
            && !over
            && surface.image.ten_bit
            && state.model.fullscreen(surface.id)
            && state
                .render
                .output_color
                .as_ref()
                .is_some_and(|o| o.description == h.source);
        let path = if copy {
            "copy"
        } else if over {
            "over"
        } else if direct {
            "direct"
        } else {
            "fallback"
        };

        h.above.set(if direct { above } else { Rect::default() });
        h.shadow
            .set(!direct || filtered || (over && !above.is_empty()));

        if h.path.replace(Some(path)) != Some(path) {
            state.dirty.add(area);
            state.trace.push(Event::HdrSurface(surface.id, path));
        }
    }

    prepare_shadows(state);

    state.hdr.active = active;
}

/// Clears the SDR rows under HDR overlays and redraws the SDR copy of HDR images that
/// fall back to it.
fn prepare_shadows(state: &mut State) {
    for w in &mut state.surfaces {
        if w.image
            .hdr
            .as_ref()
            .is_some_and(|h| h.path.get() == Some("over") && !h.shadow.get())
        {
            // The SDR pass paints only the backdrop of a linear-light overlay.
            w.image.solid_rows.fill(Some([0; 4]));
            w.image.hdr.as_mut().unwrap().stale = true;
        }

        if let Some(h) = &mut w.image.hdr
            && w.rect.is_some()
            && h.stale
            && h.shadow.get()
        {
            let shadow = Shadow {
                pixels: &mut w.image.pixels,
                solid_rows: &mut w.image.solid_rows,
                stride: w.image.w as usize,
                ten_bit: w.image.ten_bit,
                alpha: w.image.alpha,
            };

            let full = Rect::new(0, 0, w.image.w, w.image.h);
            mirror(h, shadow, full, state.shm.pool.as_ref());
            h.stale = false;
        }
    }
}
