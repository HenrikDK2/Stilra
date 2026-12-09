use std::rc::Rc;

use super::{blur::TILE, cache::Pixel, tile::Entry};
use crate::state::Surface;
use wm_core::layout::Rect;
pub(super) fn opaque(s: &Surface, r: Rect) -> bool {
    let c = s.buffer_rect();

    if s.opaque.covers(Rect::new(r.x - c.x, r.y - c.y, r.w, r.h)) {
        return true;
    }

    (r.y..r.y + r.h).all(|y| {
        let row = (y - c.y) as usize;

        if let Some(pixel) = s.solid_rows[row] {
            return pixel[3] == 255;
        }

        let start = row * s.image_w as usize + (r.x - c.x) as usize;

        // A textured-only surface has no CPU pixels: unknown, so not opaque.
        s.pixels
            .as_chunks::<4>()
            .0
            .get(start..start + r.w as usize)
            .is_some_and(|row| row.iter().all(|p| p[3] == 255))
    })
}

/// Geometry and blend state shared by every tap of a backdrop tile.
pub(super) struct Source<'a> {
    surface: &'a Surface,
    tile: Rect,
    content: Rect,
    buffer: Rect,
    border: Option<Pixel>,
    outline: crate::render::outline::Outline,
    opaque: bool,
    filtered: bool,
    filter_area: Rect,
    limited: bool,
}

impl<'a> Source<'a> {
    pub fn new(surface: &'a Surface) -> Self {
        let content = surface.content();
        let buffer = surface.buffer_rect();

        Self {
            surface,
            tile: surface.rect.unwrap(),
            content,
            buffer,
            border: surface
                .border
                .then(|| crate::render::fill::premultiplied(surface.outline.inactive)),
            outline: crate::render::outline::Outline::for_surface(surface, surface.rect.unwrap()),
            opaque: surface.full_opacity(),
            filtered: surface.effects.blur != 0 || surface.effects.frost != 0,
            filter_area: content.clip(buffer),
            limited: surface.blur_limited(),
        }
    }

    pub fn filters(&self, x: i32, y: i32) -> bool {
        let surface = self.surface;
        self.filtered
            && contains(self.filter_area, x, y)
            && (!self.opaque || surface.alpha && !opaque(surface, Rect::new(x, y, 1, 1)))
            && (!self.limited || surface.blurs_at(x, y))
    }

    pub fn filtered(&self) -> bool {
        self.filtered
    }

    pub fn covers_filtered(&self, area: Rect) -> bool {
        self.filtered
            && !self.opaque
            && !self.limited
            && area.w > 0
            && area.h > 0
            && area.clip(self.filter_area).clip(self.tile) == area
    }

    pub fn sample(&self, x: i32, y: i32, out: &mut Pixel) {
        if !contains(self.tile, x, y) {
            return;
        }

        let inside = contains(self.content, x, y);

        if inside {
            self.sample_content(x, y, out);
        }

        // The focus highlight belongs to the final border paint.
        if let Some(pixel) = self.border
            && if self.outline.rounded() {
                self.outline.covers(x, y)
            } else {
                !inside
            }
        {
            stilra_sys::opacity::blend(
                std::slice::from_mut(out),
                std::slice::from_ref(&pixel),
                stilra_sys::opacity::Backdrop::Frame,
                100,
                true,
            );
        }
    }

    fn sample_content(&self, x: i32, y: i32, out: &mut Pixel) {
        let surface = self.surface;
        let (column, row) = (x - self.buffer.x, y - self.buffer.y);

        if !contains(self.buffer, x, y) {
            if surface.force_opaque {
                *out = [0, 0, 0, 255];
            }

            return;
        }

        let pixel = surface
            .solid_rows
            .get(row as usize)
            .copied()
            .flatten()
            .unwrap_or_else(|| {
                surface.pixels.as_chunks::<4>().0[(row * surface.image_w + column) as usize]
            });

        if !surface.alpha && self.opaque {
            *out = pixel;
            out[3] = 255;
            return;
        }

        crate::handlers::alpha_modifier::blend(
            std::slice::from_mut(out),
            std::slice::from_ref(&pixel),
            stilra_sys::opacity::Backdrop::Frame,
            surface.effects.opacity,
            surface.alpha_modifier.current(),
            surface.alpha && !surface.force_opaque,
        );
    }
}

fn contains(rect: Rect, x: i32, y: i32) -> bool {
    x >= rect.x && y >= rect.y && x < rect.x + rect.w && y < rect.y + rect.h
}

pub(super) struct SampledTile {
    pub backdrop: Rc<Entry>,
    pub blended: Option<Rc<Vec<Pixel>>>,
}

impl SampledTile {
    pub fn sample(&self, source: &Source<'_>, (tx, ty): (i32, i32), (x, y): (i32, i32)) -> Pixel {
        let (column, row) = (x - tx, y - ty);

        if let Some(blended) = &self.blended {
            return blended[(row * TILE + column) as usize];
        }

        let mut out = self.backdrop.pixel(column, row);
        source.sample(x, y, &mut out);

        out
    }
}

struct BlendTile {
    surface: u32,
    origin: (i32, i32),
    backdrop: Rc<Entry>,
    pixels: Rc<Vec<Pixel>>,
}

/// One paint visit sees immutable source buffers. Bound how many fully sampled
/// lower tiles can be shared by neighboring filter footprints in that visit.
#[derive(Default)]
pub(super) struct SampleCache {
    tiles: [Option<BlendTile>; 32],
}

impl SampleCache {
    pub fn blended(
        &mut self,
        surface: &Surface,
        source: &Source<'_>,
        (x, y): (i32, i32),
        backdrop: &Rc<Entry>,
    ) -> Option<Rc<Vec<Pixel>>> {
        // The percentage blend uses the same integer row rounding as a tap.
        if surface.alpha
            || surface.alpha_modifier.current() != crate::handlers::alpha_modifier::OPAQUE
            || !source.covers_filtered(Rect::new(x, y, TILE, TILE))
        {
            return None;
        }

        let tile_index = (x / TILE + 3 * (y / TILE)) as u32;
        let slot = tile_index.wrapping_add(surface.id.wrapping_mul(5));
        let slot = &mut self.tiles[slot as usize % 32];

        if let Some(tile) = slot
            && tile.surface == surface.id
            && tile.origin == (x, y)
            && Rc::ptr_eq(&tile.backdrop, backdrop)
        {
            return Some(tile.pixels.clone());
        }

        let mut pixels = vec![[0; 4]; (TILE * TILE) as usize];

        let rows = pixels.as_chunks_mut::<{ TILE as usize }>().0;

        for (row, dest) in rows.iter_mut().enumerate() {
            backdrop.blend_span(surface, source.buffer, (x, y), (x, y + row as i32), dest);
        }

        let pixels = Rc::new(pixels);
        *slot = Some(BlendTile {
            surface: surface.id,
            origin: (x, y),
            backdrop: backdrop.clone(),
            pixels: pixels.clone(),
        });
        Some(pixels)
    }
}
