use wm_view_model::coverage;
mod foreground;
pub(crate) use wm_view_model::foregrounds::Foregrounds;
mod gpu;
#[cfg(feature = "unit-tests")]
mod gpu_tests;
mod mirror;
mod paths;
mod pixels;
mod shown;
use super::image_rect;
use crate::state::{PixelStorage, State, Surface};

use gpu::reread_stale_half_floats;
pub(crate) use gpu::{invalidate_shadows, sampled_with as mark_gpu_sampled};
use mirror::{Shadow, mirror};
#[cfg(feature = "unit-tests")]
pub(crate) use paths::plan_unified;
pub(crate) use paths::{ensure_shadow, plan, release_shadow};
pub(crate) use pixels::{sdr_description, shadow_white};
use std::cell::{Cell, RefCell};
use stilra_color::{ColorDescription, Rows, Transfer};
use stilra_sys_dmabuf::pool::Pool;
use wm_core::layout::Rect;

pub(crate) struct Image {
    raw: PixelStorage,
    raw_rows: Vec<Option<[u8; 4]>>,
    source: ColorDescription,
    fallback: Option<(bool, u32, Rows)>,
    /// Reference white baked into a relative half-float PQ readback (`f32::to_bits`).
    read_white: Option<u32>,
    stale: bool,
    /// The renderer converts the sampled buffer; `raw` stays empty (`gpu::converted`).
    gpu: bool,
    pub(super) path: Cell<Option<Path>>,
    /// Bounds of SDR drawing above this native image, in output coordinates.
    pub(super) above: Cell<Rect>,
    pub(super) coverage: RefCell<coverage::Coverage>,
    /// A filtered backdrop or a mixed alpha stack still needs the SDR shadow.
    pub(super) shadow: Cell<bool>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Path {
    Fallback,
    Direct,
    Over,
    Copy,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum ReadWhite {
    /// Fresh buffer pixels replace `raw`: clear any previous baked `read_white`.
    Clear,
    /// Bufferless commit preserved `raw`: keep existing baked `read_white`.
    Preserve,
    /// Landed relative half-float PQ readback baked at this reference white.
    Baked(f32),
}

impl Path {
    /// Stable names in frame traces.
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Fallback => "fallback",
            Self::Direct => "direct",
            Self::Over => "over",
            Self::Copy => "copy",
        }
    }
}

impl Image {
    fn new(source: ColorDescription) -> Self {
        Self {
            raw: Default::default(),
            raw_rows: Vec::new(),
            source,
            fallback: None,
            read_white: None,
            stale: true,
            gpu: false,
            path: Default::default(),
            above: Default::default(),
            coverage: Default::default(),
            shadow: Default::default(),
        }
    }

    /// Path that paints the native image in output space ("direct", "over" or
    /// "copy"); `None` while the SDR shadow shows it.
    pub(crate) fn output_path(&self) -> Option<Path> {
        self.path.get().filter(|path| *path != Path::Fallback)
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

    pub(super) fn shadow_mismatch(&self, ten_bit: bool, white: f32) -> bool {
        let bits = sdr_description(white).luminance.reference_white.to_bits();
        self.fallback
            .as_ref()
            .is_none_or(|(ten, cached, _)| *ten != ten_bit || *cached != bits)
    }

    pub(crate) fn note_read_white(&mut self, white: f32) {
        let white = sdr_description(white).luminance.reference_white;
        self.read_white = Some(white.to_bits());
    }

    pub(crate) fn read_white_mismatch(&self, white: f32) -> bool {
        let bits = sdr_description(white).luminance.reference_white.to_bits();
        self.read_white.is_some_and(|baked| baked != bits)
    }

    pub(super) fn shadow_white_for(&self, white: f32) -> f32 {
        self.read_white.map_or(white, f32::from_bits)
    }

    #[cfg(feature = "unit-tests")]
    pub(crate) fn read_white(&self) -> Option<f32> {
        self.read_white.map(f32::from_bits)
    }
}

/// Wider-gamut, PQ, HLG or extended-range content: it takes the HDR light pass. SDR-range
/// content (sRGB primaries, sRGB or gamma 2.2 transfer, nothing above SDR white) keeps its
/// SDR shadow, converted as in SDR mode, and composes and blends in the SDR scene.
pub(crate) fn hdr_content(source: &ColorDescription) -> bool {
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
pub(crate) fn content_on(state: &State, area: Rect) -> bool {
    !state.session.lock.locked()
        && state.surfaces.iter().any(|w| {
            if w.rect.is_none() || !w.mapped || w.x.client.is_some() {
                return false;
            }

            let overlap = image_rect(w).clip(area);
            !overlap.is_empty()
                && hdr_content(state.surface_color(w))
                && !state.occluded_on(w, overlap)
        })
}

impl State {
    /// Notes whether a shown or captured window has HDR content, once every window has its place.
    pub(crate) fn note_hdr_visibility(&mut self) {
        self.hdr.active = self.surfaces.iter().any(|surface| {
            (surface.rect.is_some() || surface.visual.is_some() || surface.captured)
                && surface
                    .image
                    .hdr
                    .as_ref()
                    .is_some_and(|image| hdr_content(&image.source))
        });
    }
}

pub(crate) fn import(state: &mut State, index: usize) {
    import_with(state, index, ReadWhite::Clear);
}

pub(crate) fn import_with(state: &mut State, index: usize, read_white: ReadWhite) {
    let w = &state.surfaces[index];

    if crate::gpu::dmabuf::samples_current(&state.render.gpu, w) {
        gpu::sampled(state, index);
        return;
    }

    // The default sRGB description (Firefox, GTK) is no description: nothing to convert.
    let default = w.x.client.is_some() || *w.current_color() == ColorDescription::default();

    if w.image.hdr.is_none() && !w.image.ten_bit && default {
        return;
    }

    // The conversion below reads `Surface::pixels`; a textured-only surface has none.
    if w.image.upload.lazy {
        state.materialize_pixels(index, crate::profile::storage::Read::Hdr);
    }

    let w = &state.surfaces[index];

    let src = if w.x.client.is_some() {
        ColorDescription::default()
    } else {
        // A half-float buffer's pixels are its PQ copy (`gpu::dmabuf::pq_read`).
        *crate::gpu::dmabuf::pixels_color(w)
    };

    let white = shadow_white(state, w);
    let pool = state.shm.pool.as_ref();
    let surface = &mut state.surfaces[index];
    surface.materialize_scaled_pixels();
    surface.scaling.gpu_pixels = None;
    finish(surface, src, white, read_white, &mut state.hdr.active, pool);
}

// Restore the native image before shm applies possibly partial damage.
pub(crate) fn begin(surface: &mut Surface) {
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
