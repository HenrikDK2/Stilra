use crate::{Face, Read, outline::Point};
use shared_raster::{FillRule, Mask, Path};
use std::collections::VecDeque;
use std::sync::Arc;

pub struct Bitmap {
    pub mask: Mask,
    pub left: i32,
    pub top: i32,
}

impl Face<'_> {
    /// Offset is in quarters of a pixel. Place the bitmap at the rounded baseline.
    pub fn raster(&self, id: u16, quarter: u8, darken: bool) -> Option<Bitmap> {
        let mut outline = self.font.outline(id, &self.coords, 0, &mut 4096)?;
        let scale = self.px / self.font.units as f32;
        let x_height = self
            .font
            .table(b"OS/2")
            .and_then(|t| t.i16(86))
            .unwrap_or(0) as f32
            * scale;
        let snap = if x_height >= 1. {
            x_height.round() / x_height
        } else {
            1.
        };
        let (mut min_x, mut min_y, mut max_x, mut max_y) = (
            f32::INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
        );
        for p in &mut outline.points {
            p.x = p.x * scale + (quarter % 4) as f32 * 0.25;
            p.y *= -scale * snap;
            min_x = min_x.min(p.x);
            min_y = min_y.min(p.y);
            max_x = max_x.max(p.x);
            max_y = max_y.max(p.y);
        }
        if outline.points.is_empty() {
            return Some(Bitmap {
                mask: Mask::default(),
                left: 0,
                top: 0,
            });
        }
        let left = min_x.floor();
        let top = min_y.floor();
        let width = (max_x.ceil() - left) as usize;
        let height = (max_y.ceil() - top) as usize;
        if width.checked_mul(height)? > 4_194_304 {
            return None;
        }
        for p in &mut outline.points {
            p.x -= left;
            p.y -= top
        }
        let mut path = Path::new();
        let mut start = 0;
        for end in outline.ends {
            contour(&mut path, &outline.points[start..=end]);
            start = end + 1;
        }
        let mut mask = Mask::new(width, height);
        mask.fill(&path, FillRule::NonZero);
        if darken && self.px <= 16. {
            for coverage in &mut mask.pixels {
                let value = *coverage as u32;
                *coverage = (value + value * (255 - value) / 1530) as u8;
            }
        }
        Some(Bitmap {
            mask,
            left: left as i32,
            top: top as i32,
        })
    }
}

fn midpoint(a: Point, b: Point) -> Point {
    Point {
        x: (a.x + b.x) * 0.5,
        y: (a.y + b.y) * 0.5,
        on: true,
    }
}

fn contour(path: &mut Path, points: &[Point]) {
    let first = points[0];
    let last = points[points.len() - 1];
    let start = if first.on {
        first
    } else if last.on {
        last
    } else {
        midpoint(first, last)
    };
    path.move_to(start.x, start.y);
    let mut control = None;
    for &p in &points[usize::from(first.on)..] {
        if let Some(prev) = control.take() {
            let end = if p.on { p } else { midpoint(prev, p) };
            path.quad_to(prev.x, prev.y, end.x, end.y);
        } else if p.on {
            path.line_to(p.x, p.y)
        }
        if !p.on {
            control = Some(p)
        }
    }
    if let Some(p) = control {
        path.quad_to(p.x, p.y, start.x, start.y)
    }
    path.close();
}

struct Entry {
    font: Arc<[u8]>,
    key: (u16, u32, u16, u8, bool),
    bitmap: Bitmap,
}

/// Entries are held most recently used first. Each retains its font identity.
pub struct GlyphCache {
    capacity: usize,
    entries: VecDeque<Entry>,
}

impl GlyphCache {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            entries: VecDeque::new(),
        }
    }

    pub fn get(&mut self, face: &Face<'_>, id: u16, quarter: u8, darken: bool) -> Option<&Bitmap> {
        if self.capacity == 0 {
            return None;
        }
        let key = (id, face.px.to_bits(), face.weight, quarter % 4, darken);
        if let Some(i) = self
            .entries
            .iter()
            .position(|e| e.key == key && Arc::ptr_eq(&e.font, &face.font.data))
        {
            let entry = self.entries.remove(i)?;
            self.entries.push_front(entry);
        } else {
            let bitmap = face.raster(id, quarter, darken)?;
            if self.entries.len() == self.capacity {
                self.entries.pop_back();
            }
            self.entries.push_front(Entry {
                font: face.font.data.clone(),
                key,
                bitmap,
            });
        }
        Some(&self.entries.front()?.bitmap)
    }
}
