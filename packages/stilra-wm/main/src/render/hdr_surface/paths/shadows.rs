//! SDR shadow lifecycle and synchronous mirroring for HDR surfaces that fall back
//! to the SDR scene or feed per-window CPU captures.
use super::super::{Path, Shadow, hdr_content, mirror};
use crate::commit::dmabuf::renderer_damage::GpuDamageRenderer;
use crate::state::{State, Surface};
use wm_core::layout::Rect;

pub(super) fn has_captured_hdr(state: &State) -> bool {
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
        .map(|w| super::super::shadow_white(state, w))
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
pub(super) fn prepare_shadows(
    state: &mut State,
    mut gpu: Option<&mut crate::gpu::Renderer>,
    unified_hdr: bool,
) -> bool {
    prepare_shadows_with(state, unified_hdr, |state_gpu, w| {
        if let Some(gpu) = gpu.as_deref_mut().or(state_gpu.as_mut()) {
            gpu.damage_full(w);
        }
    })
}

pub(super) fn prepare_shadows_with(
    state: &mut State,
    unified_hdr: bool,
    mut on_mirror: impl FnMut(&mut Option<crate::gpu::Renderer>, &Surface),
) -> bool {
    let mut captured_hdr = false;

    for index in 0..state.surfaces.len() {
        let white = super::super::shadow_white(state, &state.surfaces[index]);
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

        if !unified_hdr
            && w.image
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
