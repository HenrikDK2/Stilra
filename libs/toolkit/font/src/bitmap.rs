use crate::{
    Face, Read,
    outline::{Outline, Point},
};

use std::collections::VecDeque;
use std::sync::Arc;
use stilra_raster::{FillRule, Mask, Path};

/// Most glyph records one outline may expand to, including composite parts.
const OUTLINE_GLYPH_BUDGET: usize = 4096;

/// Byte offset of `sxHeight` in the `OS/2` table.
const OS2_X_HEIGHT: usize = 86;

/// Largest mask, in pixels, a single glyph may rasterize to.
const MAX_MASK_PIXELS: usize = 4_194_304;

/// Largest pixel size that receives coverage darkening.
const DARKEN_MAX_PX: f32 = 16.;

/// Fit stems in small UI text, including 13 logical px at 2×.
const STEM_SNAP_MAX_PX: f32 = 26.;

/// Ignore short details when choosing a stem edge.
const MIN_STEM_EDGE_PX: f32 = 3.;

/// Subpixel offsets per pixel.
const SUBPIXEL_STEPS: u8 = 4;

/// A rasterized glyph coverage mask and its position relative to the pen.
pub struct Bitmap {
    pub mask: Mask,
    pub left: i32,
    pub top: i32,
}

/// Pixel-space bounding box of a scaled outline.
struct Bounds {
    min_x: f32,
    min_y: f32,
    max_x: f32,
    max_y: f32,
}

impl Bounds {
    const EMPTY: Self = Self {
        min_x: f32::INFINITY,
        min_y: f32::INFINITY,
        max_x: f32::NEG_INFINITY,
        max_y: f32::NEG_INFINITY,
    };

    #[inline]
    fn include(&mut self, point: Point) {
        self.min_x = self.min_x.min(point.x);
        self.min_y = self.min_y.min(point.y);
        self.max_x = self.max_x.max(point.x);
        self.max_y = self.max_y.max(point.y);
    }
}

impl Face<'_> {
    /// Offset is in quarters of a pixel. Place the bitmap at the rounded baseline.
    /// At phase zero, small glyphs align their dominant vertical edge to the pixel grid.
    pub fn raster(&self, id: u16, quarter: u8, darken: bool) -> Option<Bitmap> {
        let mut budget = OUTLINE_GLYPH_BUDGET;
        let mut outline = self.font.outline(id, &self.coords, 0, &mut budget)?;
        let scale = self.scale();
        let snap = self.x_height_snap(scale);

        // Scale to pixels with y pointing down, apply the horizontal offset,
        // and stretch vertically so the x-height lands on a whole pixel.
        let mut bounds = Bounds::EMPTY;
        let phase = quarter % SUBPIXEL_STEPS;

        let offset = if phase == 0 && self.px <= STEM_SNAP_MAX_PX {
            stem_offset(&outline, scale)
        } else {
            f32::from(phase) * 0.25
        };

        for point in &mut outline.points {
            point.x = point.x * scale + offset;
            point.y *= -scale * snap;
            bounds.include(*point);
        }

        if outline.points.is_empty() {
            return Some(Bitmap {
                mask: Mask::default(),
                left: 0,
                top: 0,
            });
        }

        let left = bounds.min_x.floor();
        let top = bounds.min_y.floor();
        let width = (bounds.max_x.ceil() - left) as usize;
        let height = (bounds.max_y.ceil() - top) as usize;

        if width.checked_mul(height)? > MAX_MASK_PIXELS {
            return None;
        }

        for point in &mut outline.points {
            point.x -= left;
            point.y -= top
        }

        let mut path = Path::new();
        let mut start = 0;

        for end in outline.ends {
            contour(&mut path, &outline.points[start..=end]);
            start = end + 1;
        }

        let mut mask = Mask::new(width, height);
        mask.fill(&path, FillRule::NonZero);

        if darken && self.px <= DARKEN_MAX_PX {
            darken_coverage(&mut mask);
        }

        Some(Bitmap {
            mask,
            left: left as i32,
            top: top as i32,
        })
    }

    /// Vertical stretch that rounds the scaled x-height to whole pixels.
    #[inline]
    fn x_height_snap(&self, scale: f32) -> f32 {
        let x_height = self
            .font
            .table(b"OS/2")
            .and_then(|os2| os2.i16(OS2_X_HEIGHT))
            .unwrap_or(0) as f32
            * scale;

        if x_height >= 1. {
            x_height.round() / x_height
        } else {
            1.
        }
    }
}

/// Translate the whole outline to sharpen one side of the dominant stem.
/// A translation preserves stem width, counters and the layout advance.
fn stem_offset(outline: &Outline, scale: f32) -> f32 {
    let mut start = 0;
    let mut longest = 0.;
    let mut anchor: f32 = 0.;

    for &end in &outline.ends {
        let mut previous = outline.points[end];

        for &point in &outline.points[start..=end] {
            if previous.on && point.on && previous.x == point.x {
                let length = (previous.y - point.y).abs() * scale;
                let edge = point.x * scale;

                if length > longest || (length == longest && edge < anchor) {
                    longest = length;
                    anchor = edge;
                }
            }

            previous = point;
        }

        start = end + 1;
    }

    if longest >= MIN_STEM_EDGE_PX {
        anchor.round() - anchor
    } else {
        0.
    }
}

/// Boost partial coverage so thin stems at small sizes stay legible.
///
/// Adds `coverage / 255` of one sixth of the missing coverage
/// (`1530 = 6 * 255`), so empty and full pixels stay unchanged.
#[inline]
fn darken_coverage(mask: &mut Mask) {
    for coverage in &mut mask.pixels {
        let value = *coverage as u32;
        *coverage = (value + value * (255 - value) / 1530) as u8;
    }
}

/// The on-curve point halfway between two points.
#[inline]
fn midpoint(first: Point, second: Point) -> Point {
    Point {
        x: (first.x + second.x) * 0.5,
        y: (first.y + second.y) * 0.5,
        on: true,
    }
}

/// Append one closed TrueType contour of quadratic curves to `path`.
///
/// Consecutive off-curve points imply an on-curve point at their midpoint.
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

    for &point in &points[usize::from(first.on)..] {
        if let Some(previous) = control.take() {
            let end = if point.on {
                point
            } else {
                midpoint(previous, point)
            };
            path.quad_to(previous.x, previous.y, end.x, end.y);
        } else if point.on {
            path.line_to(point.x, point.y)
        }

        if !point.on {
            control = Some(point)
        }
    }

    if let Some(last_control) = control {
        path.quad_to(last_control.x, last_control.y, start.x, start.y)
    }

    path.close();
}

/// Everything that changes a rasterized glyph, apart from the font itself.
#[derive(Clone, Copy, PartialEq)]
struct CacheKey {
    id: u16,
    /// Bit pattern of the pixel size, so equal sizes compare equal.
    px_bits: u32,
    weight: u16,
    quarter: u8,
    darken: bool,
}

struct Entry {
    font: Arc<[u8]>,
    key: CacheKey,
    bitmap: Bitmap,
}

/// Entries are held most recently used first. Each retains its font identity.
pub struct GlyphCache {
    capacity: usize,
    entries: VecDeque<Entry>,
}

impl GlyphCache {
    /// Bytes reserved for cached coverage masks.
    pub fn retained_bytes(&self) -> usize {
        self.entries
            .iter()
            .map(|entry| entry.bitmap.mask.pixels.capacity())
            .sum()
    }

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

        let key = CacheKey {
            id,
            px_bits: face.px.to_bits(),
            weight: face.weight,
            quarter: quarter % SUBPIXEL_STEPS,
            darken,
        };

        let hit = self
            .entries
            .iter()
            .position(|entry| entry.key == key && Arc::ptr_eq(&entry.font, &face.font.data));

        if let Some(index) = hit {
            let entry = self.entries.remove(index)?;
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
