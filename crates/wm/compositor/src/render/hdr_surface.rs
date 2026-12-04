#[path = "hdr_pixels.rs"]
mod pixels;
use super::{image_rect, visibility};
use crate::{
    effects::Scene,
    state::{PixelStorage, State, Surface},
    trace::Event,
};
use pixels::{convert_run, sdr, transform};
use std::cell::{Cell, RefCell};
use wm_color::{ColorDescription, Transform};
use wm_core::layout::Rect;

pub(crate) struct Image {
    raw: PixelStorage,
    raw_rows: Vec<Option<[u8; 4]>>,
    source: ColorDescription,
    fallback: Transform,
    output: RefCell<Option<pixels::Output>>,
    stale: bool,
    path: Cell<Option<&'static str>>,
}

impl Image {
    fn new(source: ColorDescription) -> Self {
        Self {
            raw: Default::default(),
            raw_rows: Vec::new(),
            source,
            fallback: transform(source, ColorDescription::default()),
            output: Default::default(),
            stale: true,
            path: Default::default(),
        }
    }

    fn swap(&mut self, pixels: &mut PixelStorage, rows: &mut Vec<Option<[u8; 4]>>) {
        std::mem::swap(&mut self.raw, pixels);
        std::mem::swap(&mut self.raw_rows, rows);
    }
}

pub(crate) fn visibility(s: &mut State) {
    s.hdr_active = s.surfaces.iter().any(|w| {
        w.rect.is_some()
            && w.hdr
                .as_ref()
                .is_some_and(|h| h.source != ColorDescription::default())
    });
}
pub(crate) fn import(s: &mut State, index: usize) {
    let w = &s.surfaces[index];
    if w.hdr.is_none() && !w.ten_bit && w.color.is_none() {
        return;
    }
    let src = if w.xclient.is_some() {
        ColorDescription::default()
    } else {
        *s.surface_color(w)
    };
    finish(&mut s.surfaces[index], src, &mut s.hdr_active);
}

// Restore the native image before shm applies possibly partial damage.
pub(crate) fn begin(s: &mut Surface) {
    if let Some(h) = &mut s.hdr {
        h.swap(&mut s.pixels, &mut s.solid_rows);
    }
}

fn finish(s: &mut Surface, src: ColorDescription, active: &mut bool) {
    if !s.mapped {
        s.hdr = None;
        return;
    }
    let full = Rect::new(0, 0, s.image_w, s.image_h);
    if !s.ten_bit && src == ColorDescription::default() {
        if s.hdr.take().is_some() {
            s.damage.add(full);
        }
        return;
    }
    let image = s.hdr.get_or_insert_with(|| {
        s.damage.add(full);
        Box::new(Image::new(src))
    });
    if image.source != src {
        if src == ColorDescription::default() {
            image.path.set(None);
        }
        image.source = src;
        image.fallback = transform(src, ColorDescription::default());
        *image.output.get_mut() = None;
        s.damage.add(full);
    }
    image.swap(&mut s.pixels, &mut s.solid_rows);
    let stride = s.image_w as usize;
    if s.pixels.len() != image.raw.len() {
        s.pixels = PixelStorage::new(image.raw.len());
        s.damage.add(full);
    }
    s.solid_rows.resize(image.raw_rows.len(), None);
    if src == ColorDescription::default() || image.path.get() == Some("fallback") {
        for area in s.damage.iter() {
            mirror(
                image,
                &mut s.pixels,
                &mut s.solid_rows,
                stride,
                area.clip(full),
                s.ten_bit,
                s.alpha,
            );
        }
    } else if !s.damage.is_empty() {
        image.stale = true;
    }
    *active |= src != ColorDescription::default();
}

fn mirror(
    image: &Image,
    pixels: &mut PixelStorage,
    solid_rows: &mut [Option<[u8; 4]>],
    stride: usize,
    r: Rect,
    ten_bit: bool,
    alpha: bool,
) {
    if r.w == 0 {
        return;
    }

    for y in r.y as usize..(r.y + r.h) as usize {
        let at = y * stride + r.x as usize;
        if let Some(color) = image.raw_rows.get(y).copied().flatten() {
            solid_rows[y] = Some(sdr(&image.fallback, color, ten_bit, alpha));
            continue;
        }
        if let Some(old) = solid_rows.get_mut(y).and_then(Option::take) {
            pixels[y * stride * 4..(y + 1) * stride * 4]
                .as_chunks_mut::<4>()
                .0
                .fill(old);
        }
        let bytes = at * 4..(at + r.w as usize) * 4;
        convert_run(&image.raw[bytes.clone()], &mut pixels[bytes], |p| {
            sdr(&image.fallback, p, ten_bit, alpha)
        });
    }
}

pub(crate) fn plan(s: &mut State) {
    if !s.hdr_active || s.dirty.is_empty() {
        return;
    }
    let bounds = s.bounds();
    let scene = Scene {
        surfaces: &s.surfaces,
        model: &s.model,
        bounds,
    };
    let mut active = false;
    // Resolve upper paths first so lower HDR images can feed HDR overlays.
    for i in (0..scene.ordered().count()).rev() {
        let surface = scene.ordered().nth(i).unwrap();
        let Some(h) = &surface.hdr else { continue };
        if surface.rect.is_none() || h.source == ColorDescription::default() {
            continue;
        }
        active = true;
        let area = image_rect(surface).clip(bounds);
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
                            && w.hdr.as_ref().is_some_and(|h| {
                                matches!(h.path.get(), Some("over" | "direct" | "copy"))
                            }))
                })
            });
        let effects_below = s.effects_enabled
            && scene.ordered().take_while(|w| w.id != surface.id).any(|w| {
                w.rect.is_some_and(intersects) && (w.effects.blur > 0 || w.effects.frost > 0)
            });
        let direct = s.output_color.is_some()
            && !effects_below
            && !covered
            && surface.effects.opacity == 100
            && surface.effects.blur == 0
            && surface.effects.frost == 0
            && !s.banner.as_ref().is_some_and(|b| intersects(b.rect));
        let over = direct && !visibility::opaque_image(surface, area);
        let copy = direct
            && !over
            && surface.ten_bit
            && s.model.fullscreen(surface.id)
            && s.output_color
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
    for w in &mut s.surfaces {
        if w.hdr.as_ref().is_some_and(|h| h.path.get() == Some("over")) {
            // The SDR pass paints only the backdrop of a linear-light overlay.
            w.solid_rows.fill(Some([0; 4]));
            w.hdr.as_mut().unwrap().stale = true;
        }
        if let Some(h) = &mut w.hdr
            && w.rect.is_some()
            && h.stale
            && h.path.get() == Some("fallback")
        {
            mirror(
                h,
                &mut w.pixels,
                &mut w.solid_rows,
                w.image_w as usize,
                Rect::new(0, 0, w.image_w, w.image_h),
                w.ten_bit,
                w.alpha,
            );
            h.stale = false;
        }
    }
    s.hdr_active = active;
}

pub(super) fn covers_output(s: &State) -> bool {
    s.surfaces.iter().any(|w| {
        w.rect.is_some()
            && w.hdr
                .as_ref()
                .is_some_and(|h| matches!(h.path.get(), Some("copy" | "direct")))
            && image_rect(w).clip(s.bounds()) == s.bounds()
    })
}

pub(crate) fn paint(s: &mut State) {
    if !s.hdr_active {
        return;
    }
    let scene = Scene {
        surfaces: &s.surfaces,
        model: &s.model,
        bounds: s.bounds(),
    };
    for surface in scene.ordered() {
        let Some(h) = &surface.hdr else { continue };
        if surface.rect.is_none() || !matches!(h.path.get(), Some("direct" | "copy" | "over")) {
            continue;
        }
        let area = image_rect(surface);
        let copy = h.path.get() == Some("copy");
        let out = s.output_color.as_mut().unwrap();
        let mut cache = h.output.borrow_mut();
        let t = (!copy)
            .then(|| pixels::Output::get(&mut cache, h.source, out.description, surface.ten_bit));
        let buffer = surface.buffer_rect();
        for r in s
            .dirty
            .iter()
            .enumerate()
            .flat_map(|(i, r)| visibility::pieces(r.clip(area), &[], s.dirty.previous(i)))
            .filter(|r| r.w > 0 && r.h > 0)
        {
            for y in r.y..r.y + r.h {
                let sy = (y - buffer.y) as usize;
                let start = sy * surface.image_w as usize + (r.x - buffer.x) as usize;
                let row = &h.raw[start * 4..(start + r.w as usize) * 4];
                let pos = (y * s.w + r.x) as usize;
                let dst = &mut out.pixels[pos..pos + r.w as usize];
                let solid = h.raw_rows.get(sy).copied().flatten();
                pixels::output_row(row, dst, solid, t, h.path.get() == Some("over"));
            }
        }
    }
}
