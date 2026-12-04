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
        if surface.alpha || surface.effects.opacity != 100 || needed.clip(visible) != needed {
            return None;
        }
        Some((
            surface.id,
            Self {
                pixels: surface.pixels.as_chunks::<4>().0,
                width: surface.image_w as usize,
                rect,
                bounds,
            },
        ))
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

    pub fn tile(
        &self,
        origin: (i32, i32),
        grid: &super::blur::Grid,
        row_step: i32,
        repeated: bool,
        frost: u8,
        above: Option<&super::tile::Entry>,
    ) -> Vec<[u8; 4]> {
        // A periodic tile in the same scene column has the same noise phase.
        if repeated && let Some(entry) = above.filter(|entry| entry.periodic()) {
            return entry.pixels.clone();
        }
        let pixels = grid.tile(origin.0, origin.1, row_step, repeated, |x, y| {
            self.sample(x, y)
        });
        super::frost::finish(pixels, frost)
    }

    pub fn sample(&self, x: i32, y: i32) -> [u8; 4] {
        let x = x.clamp(0, self.bounds.w - 1) - self.rect.x;
        let y = y.clamp(0, self.bounds.h - 1) - self.rect.y;
        self.pixels[y as usize * self.width + x as usize]
    }
}
