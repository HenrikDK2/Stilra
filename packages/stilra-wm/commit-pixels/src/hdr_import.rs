//! The commit's side of HDR pixels: convert a new buffer, or note that the renderer reads it,
//! and swap the native image out of the way before shm or importers write into it.

use crate::lazy_leave::LazyLeaveStateOps as _;
use crate::scaled::gpu::ScaledGpuSurfaceOps as _;
use stilra_color::ColorDescription;
use stilra_sys_dmabuf::pool::Pool;
use wm_commit::color::{ColorStateOps as _, ColorSurfaceOps as _};
use wm_commit_model::hdr_image::{Image, ReadWhite};
use wm_core_api::layout::Rect;
use wm_core_api::pixels::PixelStorage;
use wm_scene::mirror::{Shadow, mirror};
use wm_scene::pixels::{hdr_content, shadow_white};
use wm_state::{State, Surface};

pub fn import(state: &mut State, index: usize) {
    import_with(state, index, ReadWhite::Clear);
}

pub fn import_with(state: &mut State, index: usize, read_white: ReadWhite) {
    let w = &state.surfaces[index];

    if wm_commit_intake::sampled::samples_current(&state.render.gpu, w) {
        sampled(state, index);
        return;
    }

    // The default sRGB description (Firefox, GTK) is no description: nothing to convert.
    let default = w.x.client.is_some() || *w.current_color() == ColorDescription::default();

    if w.image.hdr.is_none() && !w.image.ten_bit && default {
        return;
    }

    // The conversion below reads `Surface::pixels`; a textured-only surface has none.
    if w.image.upload.lazy {
        state.materialize_pixels(index, wm_ops_base::profile::storage::Read::Hdr);
    }

    let w = &state.surfaces[index];

    let src = if w.x.client.is_some() {
        ColorDescription::default()
    } else {
        // A half-float buffer's pixels are its PQ copy (`gpu::dmabuf::pq_read`).
        *crate::dmabuf::half_float::pixels_color(w)
    };

    let white = shadow_white(state, w);
    let pool = state.shm.pool.as_ref();
    let surface = &mut state.surfaces[index];
    surface.materialize_scaled_pixels();
    surface.scaling.gpu_pixels = None;
    finish(surface, src, white, read_white, &mut state.hdr.active, pool);
}

// Restore the native image before shm applies possibly partial damage.
#[inline]
pub fn begin(surface: &mut Surface) {
    if let Some(h) = &mut surface.image.hdr {
        if h.is_gpu() {
            return;
        }

        h.swap(&mut surface.image.pixels, &mut surface.image.solid_rows);
    }
}

/// A resampled surface just got its buffer-size image back for importers. Leave it
/// there through `begin` and make the native physical image the resample target,
/// so the shadow never reaches importers or the resampled native image.
#[inline]
pub fn park(surface: &mut Surface) {
    let Some(h) = &mut surface.image.hdr else {
        return;
    };
    let native = std::mem::take(&mut h.raw);
    let shadow = match surface.scaling.other.as_deref_mut() {
        Some(target) if target.pixels.len() == native.len() => {
            std::mem::replace(&mut target.pixels, native)
        }
        _ => PixelStorage::default(),
    };

    h.raw = std::mem::replace(&mut surface.image.pixels, shadow);
    std::mem::swap(&mut h.raw_rows, &mut surface.image.solid_rows);
}

fn finish(
    surface: &mut Surface,
    src: ColorDescription,
    white: f32,
    read_white: ReadWhite,
    active: &mut bool,
    pool: Option<&Pool>,
) {
    if !surface.mapped {
        surface.image.hdr = None;
        return;
    }

    let full = Rect::new(0, 0, surface.image.w, surface.image.h);

    if !surface.image.ten_bit && src == ColorDescription::default() {
        if surface.image.hdr.take().is_some() {
            surface.damage.add(full);
        }

        return;
    }

    let was_gpu = surface.image.hdr.as_ref().is_some_and(|image| image.gpu);
    let image = surface.image.hdr.get_or_insert_with(|| {
        surface.damage.add(full);
        Box::new(Image::new(src))
    });
    // Pixels read back from a buffer the renderer converted until now.
    image.gpu = false;
    match read_white {
        ReadWhite::Clear => image.read_white = None,
        ReadWhite::Preserve if was_gpu => image.read_white = None,
        ReadWhite::Preserve => {}
        ReadWhite::Baked(baked) => image.note_read_white(baked),
    }

    if image.source != src {
        if !hdr_content(&src) {
            image.path.set(None);
        }

        image.source = src;
        image.fallback = None;
        surface.damage.add(full);
    }

    image.swap(&mut surface.image.pixels, &mut surface.image.solid_rows);
    let stride = surface.image.w as usize;

    if surface.image.pixels.len() != image.raw.len() {
        surface.image.pixels = PixelStorage::new(image.raw.len());
        surface.damage.add(full);
    }

    surface.image.solid_rows.resize(image.raw_rows.len(), None);
    let white = image.shadow_white_for(white);

    if !hdr_content(&src) || image.shadow.get() || surface.captured {
        if image.stale || image.shadow_mismatch(surface.image.ten_bit, white) {
            let shadow = Shadow {
                pixels: &mut surface.image.pixels,
                solid_rows: &mut surface.image.solid_rows,
                stride,
                ten_bit: surface.image.ten_bit,
                alpha: surface.image.alpha,
                white,
            };

            mirror(image, shadow, full, pool);
            image.stale = false;
            surface.damage.add(full);
        } else {
            for area in surface.damage.iter() {
                let shadow = Shadow {
                    pixels: &mut surface.image.pixels,
                    solid_rows: &mut surface.image.solid_rows,
                    stride,
                    ten_bit: surface.image.ten_bit,
                    alpha: surface.image.alpha,
                    white,
                };

                mirror(image, shadow, area.clip(full), pool);
            }
        }
    } else if !surface.damage.is_empty() {
        image.stale = true;
    }

    *active |= hdr_content(&src);
}

/// Keeps the HDR image of a sampled surface `index` in step with how the
/// renderer draws it: a pixel-less image while it converts, none otherwise.
fn sampled(state: &mut State, index: usize) {
    let converts = wm_commit_intake::sampled::converts(&state.render.gpu, &state.surfaces[index]);
    sampled_with(state, index, converts);
}

/// Updates surface `index`'s HDR image to reflect whether the renderer converts its buffer.
pub fn sampled_with(state: &mut State, index: usize, converts: bool) {
    let w = &state.surfaces[index];
    let src = if w.x.client.is_some() {
        ColorDescription::default()
    } else {
        *state.surface_color(w)
    };

    let w = &mut state.surfaces[index];
    let full = Rect::new(0, 0, w.image.w, w.image.h);

    if !converts || !w.mapped {
        if w.image.hdr.take_if(|image| image.gpu).is_some() {
            w.damage.add(full);
        }

        return;
    }

    let image = w.image.hdr.get_or_insert_with(|| {
        w.damage.add(full);
        Box::new(Image::new(src))
    });

    if !image.gpu {
        image.gpu = true;
        image.read_white = None;
        image.raw = Default::default();
        image.raw_rows = Vec::new();
        w.damage.add(full);
    }

    if image.source != src {
        if !hdr_content(&src) {
            image.path.set(None);
        }

        image.source = src;
        image.fallback = None;
        w.damage.add(full);
    }

    state.hdr.active |= hdr_content(&src);
}
