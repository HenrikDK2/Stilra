use super::cache::Pixel;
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
        s.pixels.as_chunks::<4>().0[start..start + r.w as usize]
            .iter()
            .all(|p| p[3] == 255)
    })
}

/// Geometry and blend state shared by every tap of a backdrop tile.
pub(super) struct Source<'a> {
    surface: &'a Surface,
    tile: Rect,
    content: Rect,
    buffer: Rect,
    border: Option<Pixel>,
    opaque: bool,
    filtered: bool,
}

impl<'a> Source<'a> {
    pub fn new(surface: &'a Surface) -> Self {
        Self {
            surface,
            tile: surface.rect.unwrap(),
            content: surface.content(),
            buffer: surface.buffer_rect(),
            border: surface
                .border
                .then(|| crate::render::fill::premultiplied(surface.outline.inactive)),
            opaque: surface.full_opacity(),
            filtered: surface.effects.blur != 0 || surface.effects.frost != 0,
        }
    }

    pub fn filters(&self, x: i32, y: i32) -> bool {
        let surface = self.surface;
        self.filtered
            && contains(self.content, x, y)
            && contains(self.buffer, x, y)
            && (!self.opaque || surface.alpha && !opaque(surface, Rect::new(x, y, 1, 1)))
            && surface.blurs_at(x, y)
    }

    pub fn sample(&self, x: i32, y: i32, out: &mut Pixel) {
        if !contains(self.tile, x, y) {
            return;
        }

        if !contains(self.content, x, y) {
            // The focus highlight belongs to the final border paint.
            if let Some(pixel) = self.border {
                if pixel[3] == 255 {
                    *out = pixel;
                } else {
                    stilra_sys::opacity::blend(
                        std::slice::from_mut(out),
                        std::slice::from_ref(&pixel),
                        stilra_sys::opacity::Backdrop::Frame,
                        100,
                        true,
                    );
                }
            }

            return;
        }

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
