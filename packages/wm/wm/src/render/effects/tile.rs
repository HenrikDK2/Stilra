use super::{backdrop::Image, blur::TILE, cache::Pixel};
use crate::state::Surface;
use stilra_sys::opacity::Backdrop;
use wm_core::layout::Rect;

pub(super) enum PendingBackdrop<'a> {
    Desktop,
    Wallpaper(Image<'a>),
}

pub(super) fn paint_pending(
    surface: &Surface,
    area: Rect,
    frame: &mut [u8],
    stride: usize,
    backdrop: PendingBackdrop<'_>,
    background: Pixel,
) {
    let opacity = surface.effects.opacity;
    let factor = surface.alpha_modifier.current();
    let frame = frame.as_chunks_mut::<4>().0;
    let buffer = surface.buffer_rect();
    let width = area.w as usize;

    let wallpaper = match backdrop {
        PendingBackdrop::Desktop => None,
        PendingBackdrop::Wallpaper(image) => Some(image),
    };

    for y in area.y..area.y + area.h {
        let start = y as usize * stride + area.x as usize;
        let dest = &mut frame[start..start + width];
        let row = (y - buffer.y) as usize;
        let backdrop = wallpaper.as_ref().map(|image| image.row(area.x, y, width));

        if opacity == 0 || factor == 0 {
            if let Some(backdrop) = backdrop {
                dest.copy_from_slice(backdrop);
            } else {
                dest.fill(background);
            }

            continue;
        }

        let Some(color) = surface.solid_rows.get(row).copied().flatten() else {
            let start = row * surface.image_w as usize + (area.x - buffer.x) as usize;
            crate::handlers::alpha_modifier::blend(
                dest,
                &surface.pixels.as_chunks::<4>().0[start..start + width],
                backdrop.map_or(Backdrop::Solid(background), |row| {
                    Backdrop::Rows(row, row, 0)
                }),
                opacity,
                factor,
                surface.alpha,
            );
            continue;
        };

        let Some(backdrop) = backdrop else {
            let mut pixel = background;
            crate::handlers::alpha_modifier::blend(
                std::slice::from_mut(&mut pixel),
                std::slice::from_ref(&color),
                Backdrop::Solid(background),
                opacity,
                factor,
                surface.alpha,
            );
            dest.fill(pixel);
            continue;
        };

        let source = [color; TILE as usize];

        for (dest, backdrop) in dest
            .chunks_mut(source.len())
            .zip(backdrop.chunks(source.len()))
        {
            crate::handlers::alpha_modifier::blend(
                dest,
                &source[..dest.len()],
                Backdrop::Rows(backdrop, backdrop, 0),
                opacity,
                factor,
                surface.alpha,
            );
        }
    }
}

pub(super) struct Entry {
    pub generation: u64,
    pub displaced: std::cell::Cell<bool>,
    pub used: std::cell::Cell<u64>,
    pub pixels: Vec<Pixel>,
    pub row_step: i32,
    pub stable_quality: bool,
    pub build_ns: u64,
    pub sources: Vec<(u32, Rect)>,
    pub input: Rect,
}

impl Entry {
    pub fn bytes(&self) -> usize {
        size_of::<Self>()
            + self.pixels.capacity() * size_of::<Pixel>()
            + self.sources.capacity() * size_of::<(u32, Rect)>()
    }

    pub fn periodic(&self) -> bool {
        self.pixels.len() == TILE as usize
            || (self.row_step == 1 && self.pixels.len() == (16 * TILE) as usize)
    }

    fn offset(&self, x: i32, y: i32) -> usize {
        if self.pixels.len() == TILE as usize {
            return x as usize;
        }

        if self.row_step == 1 && self.pixels.len() == (16 * TILE) as usize {
            return ((y % 16) * TILE + x) as usize;
        }

        // Grid scales and TILE are powers of two. Tile-local rows are nonnegative.
        ((y >> self.row_step.trailing_zeros()) * TILE + x) as usize
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "quality backlog: group related parameters"
    )]
    pub fn blend(&self, s: &Surface, r: Rect, x: i32, y: i32, frame: &mut [u8], stride: usize) {
        let buffer = s.buffer_rect();

        for sy in r.y..r.y + r.h {
            let dst = sy as usize * stride + r.x as usize;
            let len = r.w as usize;
            self.blend_span(
                s,
                buffer,
                (x, y),
                (r.x, sy),
                &mut frame.as_chunks_mut::<4>().0[dst..dst + len],
            );
        }
    }

    pub(super) fn blend_span(
        &self,
        surface: &Surface,
        buffer: Rect,
        (x, y): (i32, i32),
        (column, row): (i32, i32),
        dest: &mut [Pixel],
    ) {
        let len = dest.len();
        let src = self.offset(column - x, row - y);

        let next = if self.row_step == 1 || self.pixels.len() == TILE as usize {
            src
        } else {
            src + TILE as usize
        };
        let fraction = (row - y) & (self.row_step - 1);
        let weight = ((fraction * 256) >> self.row_step.trailing_zeros()) as u8;
        let solid;

        let color = surface
            .solid_rows
            .get((row - buffer.y) as usize)
            .copied()
            .flatten();

        let source = if let Some(color) = color {
            solid = [color; TILE as usize];
            &solid[..len]
        } else {
            let start = ((row - buffer.y) * surface.image_w + column - buffer.x) as usize;
            &surface.pixels.as_chunks::<4>().0[start..start + len]
        };

        crate::handlers::alpha_modifier::blend(
            dest,
            source,
            Backdrop::Rows(
                &self.pixels[src..src + len],
                &self.pixels[next..next + len],
                weight,
            ),
            surface.effects.opacity,
            surface.alpha_modifier.current(),
            surface.alpha,
        );
    }

    pub fn pixel(&self, x: i32, y: i32) -> Pixel {
        let offset = self.offset(x, y);
        let mut out = self.pixels[offset];

        let fraction = y & (self.row_step - 1);

        if fraction != 0 && self.pixels.len() > TILE as usize {
            let shift = self.row_step.trailing_zeros();
            let round = self.row_step / 2;

            for (a, b) in out.iter_mut().zip(self.pixels[offset + TILE as usize]) {
                let delta = (i32::from(b) - i32::from(*a)) * fraction + round;
                *a = (i32::from(*a) + (delta >> shift)) as u8;
            }
        }

        out
    }
}
