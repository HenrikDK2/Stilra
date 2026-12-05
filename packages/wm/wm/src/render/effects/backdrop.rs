// Direct sampling when one opaque buffer covers the complete filter footprint.
use crate::state::Surface;
use wm_core::layout::Rect;

pub struct Image<'a> {
    pixels: &'a [[u8; 4]],
    width: usize,
    rect: Rect,
    bounds: Rect,
}

impl<'a> Image<'a> {
    pub fn from_sources(sources: &[&'a Surface], input: Rect, bounds: Rect) -> Option<(u32, Self)> {
        let surface = *sources.last()?;
        let rect = surface.buffer_rect();
        let visible = surface.content().clip(rect);
        let needed = input.clip(bounds);

        if surface.alpha || !surface.full_opacity() || needed.clip(visible) != needed {
            return None;
        }

        Some((
            surface.id,
            Self::new(&surface.pixels, surface.image_w as usize, rect, bounds),
        ))
    }

    pub(super) fn new(bytes: &'a [u8], width: usize, rect: Rect, bounds: Rect) -> Self {
        Self {
            pixels: bytes.as_chunks::<4>().0,
            width,
            rect,
            bounds,
        }
    }

    pub fn repeated_rows(&self, id: u32, cached: &mut Option<(u32, bool)>) -> bool {
        if let Some((source, yes)) = *cached
            && source == id
        {
            return yes;
        }

        let yes = self.pixels[self.width..] == self.pixels[..self.pixels.len() - self.width];
        *cached = Some((id, yes));

        yes
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "quality backlog: group related parameters"
    )]
    pub fn tile(
        &self,
        origin: (i32, i32),
        grid: &super::blur::Grid,
        row_step: i32,
        repeated: bool,
        columns: std::ops::Range<i32>,
        frost: u8,
        above: Option<&super::tile::Entry>,
    ) -> Vec<[u8; 4]> {
        // A periodic tile in the same scene column has the same noise phase.
        if repeated && let Some(entry) = above.filter(|entry| entry.periodic()) {
            return entry.pixels.clone();
        }

        let pixels = grid.tile(origin, row_step, repeated, columns, |x, y| {
            self.sample(x, y)
        });
        super::frost::finish(pixels, frost)
    }

    pub fn sample(&self, x: i32, y: i32) -> [u8; 4] {
        let x = x.clamp(self.bounds.x, self.bounds.x + self.bounds.w - 1) - self.rect.x;
        let y = y.clamp(self.bounds.y, self.bounds.y + self.bounds.h - 1) - self.rect.y;

        self.pixels[y as usize * self.width + x as usize]
    }

    pub(super) fn row(&self, x: i32, y: i32, width: usize) -> &[[u8; 4]] {
        let start = (y - self.rect.y) as usize * self.width + (x - self.rect.x) as usize;
        &self.pixels[start..start + width]
    }
}

impl super::Scene<'_> {
    /// A filtered window reconstructs its backdrop from surfaces, so its
    /// covered wallpaper pixels do not need an intermediate framebuffer copy.
    pub fn paint_exposed(
        self,
        source: &Surface,
        area: Rect,
        frame: &mut [u8],
        stride: usize,
    ) -> bool {
        if source.stack >= 0
            || source.alpha
            || source.force_opaque
            || source.border
            || !source.full_opacity()
        {
            return false;
        }

        let buffer = source.buffer_rect();
        let area = area.clip(buffer).clip(source.content());
        let Some(hidden) = self
            .ordered()
            .skip_while(|s| s.id != source.id)
            .skip(1)
            .filter(|s| {
                s.rect.is_some()
                    && !s.blur_limited()
                    && (s.effects.blur != 0 || s.effects.frost != 0)
            })
            .map(|s| area.clip(s.content()).clip(s.buffer_rect()))
            .find(|r| {
                r.w > 0
                    && r.h > 0
                    && i64::from(r.w) * i64::from(r.h) * 2 >= i64::from(area.w) * i64::from(area.h)
            })
        else {
            return false;
        };
        let right = hidden.x + hidden.w;
        let bottom = hidden.y + hidden.h;

        for r in [
            Rect::new(area.x, area.y, area.w, hidden.y - area.y),
            Rect::new(area.x, bottom, area.w, area.y + area.h - bottom),
            Rect::new(area.x, hidden.y, hidden.x - area.x, hidden.h),
            Rect::new(right, hidden.y, area.x + area.w - right, hidden.h),
        ] {
            if r.w == 0 {
                continue;
            }

            for y in r.y..r.y + r.h {
                let src = ((y - buffer.y) * source.image_w + r.x - buffer.x) as usize * 4;
                let dst = (y as usize * stride + r.x as usize) * 4;
                let len = r.w as usize * 4;
                frame[dst..dst + len].copy_from_slice(&source.pixels[src..src + len]);
            }
        }
        true
    }
}
