mod gpu;
#[cfg(feature = "unit-tests")]
mod gpu_tests;
mod mirror;
mod pixels;
use super::{image_rect, visibility};
use crate::{
    effects::Scene,
    state::{PixelStorage, State, Surface},
    trace::Event,
};

use mirror::{Shadow, mirror};
use std::cell::{Cell, RefCell};
use stilra_color::{ColorDescription, Transfer};
use stilra_sys_dmabuf::pool::Pool;
use wm_core::layout::Rect;

pub(crate) struct Image {
    raw: PixelStorage,
    raw_rows: Vec<Option<[u8; 4]>>,
    source: ColorDescription,
    fallback: Option<pixels::Output>,
    output: RefCell<Option<pixels::Output>>,
    stale: bool,
    /// The renderer converts the sampled buffer; `raw` stays empty (`gpu::converted`).
    gpu: bool,
    pub(super) path: Cell<Option<&'static str>>,
}

impl Image {
    fn new(source: ColorDescription) -> Self {
        Self {
            raw: Default::default(),
            raw_rows: Vec::new(),
            source,
            fallback: None,
            output: Default::default(),
            stale: true,
            gpu: false,
            path: Default::default(),
        }
    }

    /// Path that paints the native image in output space ("direct", "over" or
    /// "copy"); `None` while the SDR shadow shows it.
    pub(crate) fn output_path(&self) -> Option<&'static str> {
        self.path
            .get()
            .filter(|path| matches!(*path, "direct" | "over" | "copy"))
    }

    /// Native image words, solid rows and source color description.
    pub(crate) fn native(&self) -> (&[u8], &[Option<[u8; 4]>], &ColorDescription) {
        (&self.raw, &self.raw_rows, &self.source)
    }

    /// Resident bytes of the native copy, for the memory gauges.
    pub(crate) fn raw_resident_bytes(&self) -> usize {
        self.raw.resident_bytes()
    }

    fn swap(&mut self, pixels: &mut PixelStorage, rows: &mut Vec<Option<[u8; 4]>>) {
        std::mem::swap(&mut self.raw, pixels);
        std::mem::swap(&mut self.raw_rows, rows);
    }
}

/// Wider-gamut, PQ, HLG or extended-range content: it takes the HDR light pass. SDR-range
/// content (sRGB primaries, sRGB or gamma 2.2 transfer, nothing above SDR white) keeps its
/// SDR shadow, converted as in SDR mode, and composes and blends in the SDR scene.
fn hdr_content(source: &ColorDescription) -> bool {
    let gamma = matches!(source.transfer, Transfer::Srgb | Transfer::Gamma22);
    let sdr = ColorDescription {
        transfer: Transfer::Gamma22,
        ..*source
    };

    !(gamma && sdr.is_sdr_passthrough())
}

/// Whether a visible surface whose image description is HDR content (`hdr_content`:
/// PQ, HLG, wider gamut or extended range, set through the colour-management
/// protocol) overlaps `area`, the canvas of one output. Read from the description,
/// not the converted image, so it holds in SDR signalling and for dmabuf clients.
/// A locked session shows none: the lock covers it.
pub(crate) fn content_on(s: &State, area: Rect) -> bool {
    !s.session.lock.locked()
        && s.surfaces.iter().any(|w| {
            if w.rect.is_none() || !w.mapped || w.x.client.is_some() {
                return false;
            }

            let overlap = image_rect(w).clip(area);
            !overlap.is_empty() && hdr_content(s.surface_color(w)) && !s.occluded_on(w, overlap)
        })
}

impl State {
    /// Notes whether a shown window has HDR content, once every window has its place.
    pub(crate) fn note_hdr_visibility(&mut self) {
        self.hdr.active = self.surfaces.iter().any(|surface| {
            surface.rect.is_some()
                && surface
                    .image
                    .hdr
                    .as_ref()
                    .is_some_and(|image| hdr_content(&image.source))
        });
    }
}

pub(crate) fn import(s: &mut State, index: usize) {
    let w = &s.surfaces[index];

    if crate::gpu::dmabuf::samples_current(&s.render.gpu, w) {
        gpu::sampled(s, index);
        return;
    }

    // The default sRGB description (Firefox, GTK) is no description: nothing to convert.
    let default = w.x.client.is_some() || *w.current_color() == ColorDescription::default();

    if w.image.hdr.is_none() && !w.image.ten_bit && default {
        return;
    }

    // The conversion below reads `Surface::pixels`; a textured-only surface has none.
    if w.image.upload.lazy {
        s.materialize_pixels(index, crate::profile::storage::Read::Hdr);
    }

    let w = &s.surfaces[index];

    let src = if w.x.client.is_some() {
        ColorDescription::default()
    } else {
        // A half-float buffer's pixels are its PQ copy (`gpu::dmabuf::pq_read`).
        *crate::gpu::dmabuf::pixels_color(w)
    };
    let pool = s.shm.pool.as_ref();
    let surface = &mut s.surfaces[index];
    surface.materialize_scaled_pixels();
    surface.scaling.gpu_pixels = None;
    finish(surface, src, &mut s.hdr.active, pool);
}

// Restore the native image before shm applies possibly partial damage.
pub(crate) fn begin(s: &mut Surface) {
    if let Some(h) = &mut s.image.hdr {
        // opt-switch: owner=lead since=2026-12-16
        if stilra_sys::opt!("hdr-gpu-skip-swap") && h.is_gpu() {
            stilra_sys::opt_active!("hdr-gpu-skip-swap");
            return;
        }

        h.swap(&mut s.image.pixels, &mut s.image.solid_rows);
    }
}

/// A resampled surface just got its buffer-size image back for importers. Leave it
/// there through `begin` and make the native physical image the resample target,
/// so the shadow never reaches importers or the resampled native image.
pub(crate) fn park(surface: &mut Surface) {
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

fn finish(s: &mut Surface, src: ColorDescription, active: &mut bool, pool: Option<&Pool>) {
    if !s.mapped {
        s.image.hdr = None;
        return;
    }

    let full = Rect::new(0, 0, s.image.w, s.image.h);

    if !s.image.ten_bit && src == ColorDescription::default() {
        if s.image.hdr.take().is_some() {
            s.damage.add(full);
        }

        return;
    }

    let image = s.image.hdr.get_or_insert_with(|| {
        s.damage.add(full);
        Box::new(Image::new(src))
    });
    // Pixels read back from a buffer the renderer converted until now.
    image.gpu = false;

    if image.source != src {
        if !hdr_content(&src) {
            image.path.set(None);
        }

        image.source = src;
        image.fallback = None;
        *image.output.get_mut() = None;
        s.damage.add(full);
    }

    image.swap(&mut s.image.pixels, &mut s.image.solid_rows);
    let stride = s.image.w as usize;

    if s.image.pixels.len() != image.raw.len() {
        s.image.pixels = PixelStorage::new(image.raw.len());
        s.damage.add(full);
    }

    s.image.solid_rows.resize(image.raw_rows.len(), None);

    if !hdr_content(&src) || image.path.get() == Some("fallback") {
        for area in s.damage.iter() {
            let shadow = Shadow {
                pixels: &mut s.image.pixels,
                solid_rows: &mut s.image.solid_rows,
                stride,
                ten_bit: s.image.ten_bit,
                alpha: s.image.alpha,
            };

            mirror(image, shadow, area.clip(full), pool);
        }
    } else if !s.damage.is_empty() {
        image.stale = true;
    }

    *active |= hdr_content(&src);
}

pub(crate) fn plan(s: &mut State) {
    if !s.hdr.active || s.dirty.is_empty() {
        return;
    }

    let scene = Scene {
        surfaces: &s.surfaces,
        model: &s.model,
        bounds: s.bounds(),
        background: s.desktop_pixel(),
    };

    let mut active = false;
    let drawn = s.drawn_area();
    let several = s.views.several();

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

        let covered = scene
            .ordered()
            .skip_while(|w| w.id != surface.id)
            .skip(1)
            .any(|w| {
                w.rect.is_some_and(|tile| {
                    let overlap = tile.clip(area);
                    intersects(tile)
                        && !(image_rect(w).clip(overlap) == overlap
                            && w.image.hdr.as_ref().is_some_and(|h| {
                                matches!(h.path.get(), Some("over" | "direct" | "copy"))
                            }))
                })
            });
        let effects_below = s.render.effects_enabled
            && scene.ordered().take_while(|w| w.id != surface.id).any(|w| {
                w.rect.is_some_and(intersects)
                    && (w.material.effects.blur > 0 || w.material.effects.frost > 0)
            });
        // One across several monitors takes the path all of them have.
        let direct = s.render.output_color.is_some()
            && area.clip(drawn) == area
            && !s.render.anim.scene_overlay()
            && (!s.mixed_hdr()
                || s.outputs
                    .iter()
                    .any(|output| output.hdr && area.clip(output.canvas) == area))
            && !effects_below
            && !covered
            && surface.full_opacity()
            && surface.material.effects.blur == 0
            && surface.material.effects.frost == 0
            && !s
                .overlays
                .banner
                .as_ref()
                .is_some_and(|b| intersects(b.rect))
            && !s.veil_active()
            && !s.capture.covers(area);
        let over = direct && !visibility::opaque_image(surface, area);
        let copy = direct
            && !over
            && surface.image.ten_bit
            && s.model.fullscreen(surface.id)
            && s.render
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

        if h.path.replace(Some(path)) != Some(path) {
            s.dirty.add(area);
            s.trace.push(Event::HdrSurface(surface.id, path));
        }
    }

    prepare_shadows(s);

    s.hdr.active = active;
}

/// Clears the SDR rows under HDR overlays and redraws the SDR copy of HDR images that
/// fall back to it.
fn prepare_shadows(state: &mut State) {
    for w in &mut state.surfaces {
        if w.image
            .hdr
            .as_ref()
            .is_some_and(|h| h.path.get() == Some("over"))
        {
            // The SDR pass paints only the backdrop of a linear-light overlay.
            w.image.solid_rows.fill(Some([0; 4]));
            w.image.hdr.as_mut().unwrap().stale = true;
        }

        if let Some(h) = &mut w.image.hdr
            && w.rect.is_some()
            && h.stale
            && h.path.get() == Some("fallback")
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
