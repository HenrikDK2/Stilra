//! How each HDR image reaches the frame: as it is, over the scene, or as its SDR copy.
use super::{Path, Shadow, foreground, hdr_content, mirror};
use crate::{
    effects::Scene,
    render::{
        animated::{Placement, reuse_vec},
        visibility,
    },
    state::{State, Surface},
    trace::Event,
};
use wm_core::layout::Rect;

thread_local! {
    static ORDER: std::cell::Cell<Vec<&'static Surface>> = Default::default();
}

struct Ordered<'a>(Vec<&'a Surface>);

impl Drop for Ordered<'_> {
    fn drop(&mut self) {
        ORDER.set(reuse_vec(std::mem::take(&mut self.0)));
    }
}

pub(crate) fn plan(state: &mut State, mut gpu: Option<&mut crate::gpu::Renderer>) {
    if !prepare(state, gpu.as_deref_mut(), true) {
        // A popup exceeded the partition limit. The regular scene handles it.
        prepare(state, gpu, false);
    }
}

fn prepare(state: &mut State, mut gpu: Option<&mut crate::gpu::Renderer>, textures: bool) -> bool {
    state.hdr.foregrounds.clear();
    if (!state.hdr.active && !has_captured_hdr(state)) || state.dirty.is_empty() {
        return true;
    }

    super::reread_stale_half_floats(state, |state, index| {
        crate::gpu::dmabuf::pq_read::reread_half_float_on(state, gpu.as_deref_mut(), index)
    });

    let scene = Scene {
        surfaces: &state.surfaces,
        model: &state.model,
        bounds: state.bounds(),
        background: state.desktop_pixel(),
    };

    let mut active = false;
    let drawn = state.drawn_area();
    let several = state.views.several();
    let mut order = Ordered(reuse_vec(ORDER.take()));
    order.0.extend(scene.ordered());

    // Resolve upper paths first so lower HDR images can feed HDR overlays.
    for (i, &surface) in order.0.iter().enumerate().rev() {
        let Some(h) = &surface.image.hdr else {
            continue;
        };

        let Some(place) = Placement::of(surface) else {
            continue;
        };
        if !hdr_content(&h.source) {
            continue;
        }

        active = true;
        let area = place.image.clip(place.content).clip(scene.bounds);

        // The monitor that shows it decides.
        if several && area.clip(drawn).is_empty() {
            continue;
        }

        // Keep the native image under SDR popups. The main scene accumulates
        // their premultiplied pixels over transparent black at this depth.
        let opaque = if surface.visual.is_some() {
            !surface.image.alpha
        } else {
            visibility::opaque_image(surface, area)
        };

        let uppers = &order.0[i + 1..];
        let mut coverage = h.coverage.borrow_mut();
        coverage.clear();
        let foreground::Stack {
            above,
            fits,
            filtered,
            replay,
        } = foreground::stack(
            state,
            surface,
            area,
            uppers.iter().copied(),
            (!opaque).then_some(&mut coverage),
            textures,
        );
        let direct = fits
            && place.opacity == 1.
            && !(h.is_gpu() && surface.visual.is_some() && surface.scaling.placement.is_some())
            && eligible(state, &order.0[..i], surface, area);
        let over = direct && !opaque;
        if over && replay {
            let native = if above.is_empty() {
                std::slice::from_ref(&area)
            } else {
                coverage.native.as_slice()
            };

            for upper in uppers.iter().copied().filter(|s| foreground::texture(s)) {
                if state.overlay_shows(upper.id) {
                    continue;
                }

                for &piece in native {
                    if !state.hdr.foregrounds.add(upper, piece) {
                        return false;
                    }
                }
            }
        }

        let path = path_for(state, surface, h, direct, over);

        h.above.set(if direct { above } else { Rect::default() });
        h.shadow
            .set(!direct || filtered || (over && !above.is_empty()) || surface.captured);

        if h.path.replace(Some(path)) != Some(path) {
            state.dirty.add(area);
            state
                .trace
                .push(Event::HdrSurface(surface.id, path.as_str()));
        }
    }

    drop(order);
    let captured = prepare_shadows(state, gpu);

    state.hdr.active = active || captured;
    true
}

fn has_captured_hdr(state: &State) -> bool {
    state.surfaces.iter().any(|surface| {
        surface.captured
            && surface
                .image
                .hdr
                .as_ref()
                .is_some_and(|image| hdr_content(&image.source))
    })
}

/// Ensures a captured HDR surface keeps its SDR shadow marked active and
/// mirrored synchronously, even before the next display compose runs.
pub(crate) fn ensure_shadow(state: &mut State, index: usize) {
    let Some(white) = state
        .surfaces
        .get(index)
        .map(|w| super::shadow_white(state, w))
    else {
        return;
    };

    let pool = state.shm.pool.as_ref();
    let Some(w) = state.surfaces.get_mut(index) else {
        return;
    };

    let Some(h) = &w.image.hdr else {
        return;
    };

    if !w.captured || !hdr_content(&h.source) {
        return;
    }

    h.shadow.set(true);
    state.hdr.active = true;
    let white = h.shadow_white_for(white);

    if (h.stale || h.shadow_mismatch(w.image.ten_bit, white)) && !h.is_gpu() {
        mirror_full(w, white, pool);
        if let Some(gpu) = &mut state.render.gpu {
            gpu.damage_full(w);
        }
    }
}

/// Drops capture-only shadow retention when an off-screen HDR surface stops
/// being captured; on-screen surfaces recompute `shadow` on the next `plan`.
pub(crate) fn release_shadow(state: &mut State, index: usize) {
    let Some(w) = state.surfaces.get(index) else {
        return;
    };

    if w.captured || w.rect.is_some() || w.visual.is_some() {
        return;
    }

    if let Some(h) = &w.image.hdr {
        h.shadow.set(false);
    }
}

fn mirror_full(w: &mut Surface, white: f32, pool: Option<&stilra_sys_dmabuf::pool::Pool>) {
    let Some(h) = &mut w.image.hdr else {
        return;
    };

    let shadow = Shadow {
        pixels: &mut w.image.pixels,
        solid_rows: &mut w.image.solid_rows,
        stride: w.image.w as usize,
        ten_bit: w.image.ten_bit,
        alpha: w.image.alpha,
        white,
    };

    let full = Rect::new(0, 0, w.image.w, w.image.h);
    mirror(h, shadow, full, pool);
    h.stale = false;
}

/// Clears the SDR rows under HDR overlays and redraws the SDR copy of HDR images that
/// fall back to it or feed a window capture.
fn prepare_shadows(state: &mut State, mut gpu: Option<&mut crate::gpu::Renderer>) -> bool {
    prepare_shadows_with(state, |state_gpu, w| {
        if let Some(gpu) = gpu.as_deref_mut().or(state_gpu.as_mut()) {
            gpu.damage_full(w);
        }
    })
}

fn prepare_shadows_with(
    state: &mut State,
    mut on_mirror: impl FnMut(&mut Option<crate::gpu::Renderer>, &Surface),
) -> bool {
    let mut captured_hdr = false;

    for index in 0..state.surfaces.len() {
        let white = super::shadow_white(state, &state.surfaces[index]);
        let pool = state.shm.pool.as_ref();
        let w = &mut state.surfaces[index];

        if let Some(h) = &w.image.hdr
            && hdr_content(&h.source)
        {
            if w.captured {
                captured_hdr = true;
                h.shadow.set(true);
            } else if w.rect.is_none() && w.visual.is_none() {
                h.shadow.set(false);
            }
        }

        if w.image
            .hdr
            .as_ref()
            .is_some_and(|h| h.path.get() == Some(Path::Over) && !h.shadow.get())
        {
            // The SDR pass paints only the backdrop of a linear-light overlay.
            w.image.solid_rows.fill(Some([0; 4]));
            w.image.hdr.as_mut().unwrap().stale = true;
        }

        if let Some(h) = &w.image.hdr
            && (w.rect.is_some() || w.visual.is_some() || w.captured)
            && h.shadow.get()
            && !h.is_gpu()
        {
            let white = h.shadow_white_for(white);
            if h.stale || h.shadow_mismatch(w.image.ten_bit, white) {
                mirror_full(w, white, pool);
                on_mirror(&mut state.render.gpu, w);
            }
        }
    }

    captured_hdr
}

fn eligible(state: &State, below: &[&Surface], surface: &Surface, area: Rect) -> bool {
    let effects_below = state.render.effects_enabled
        && below.iter().any(|w| {
            w.visual
                .map(crate::animation::Visual::visible)
                .or(w.rect)
                .is_some_and(|r| !r.clip(area).is_empty())
                && (w.material.effects.blur > 0 || w.material.effects.frost > 0)
        });
    // One across several monitors takes the path all of them have.
    state.render.output_color.is_some()
        && area.clip(state.drawn_area()) == area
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
        && !state.capture.covers(area)
}

fn path_for(
    state: &State,
    surface: &crate::state::Surface,
    image: &super::Image,
    direct: bool,
    over: bool,
) -> Path {
    if !direct {
        return Path::Fallback;
    }
    if over {
        return Path::Over;
    }

    if state.hdr_output_copy(surface, &image.source, true) {
        Path::Copy
    } else {
        Path::Direct
    }
}

#[cfg(feature = "unit-tests")]
mod tests;
