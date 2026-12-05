//! Retained rasterizations a surface keeps across frames.

use std::{collections::HashMap, mem::Discriminant};
use stilra_raster::{FillRule, Icon, IconKind, Mask, Path};

/// Rounded-shape masks kept; past this the cache restarts.
const MASK_CACHE: usize = 512;

/// Glyph icon renderers kept; past this the cache restarts.
const GLYPH_CACHE: usize = 256;

/// Size of a rounded shape in buffer pixels: `ring == 0` is a filled shape.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct ShapeKey {
    width: i32,
    height: i32,
    radius: i32,
    ring: i32,
}

/// Per-surface cache of rounded-rectangle coverage and glyph icon rasters, so
/// repainting a widget reuses its masks. Keep one per surface and pass it to
/// [`crate::Painter::new`] each frame.
///
/// ```
/// use stilra_ui::{Painter, Rect, Rgba, Shapes};
///
/// let mut shapes = Shapes::default();
/// let mut pixels = vec![0; 64 * 32];
/// let mut painter = Painter::new(&mut pixels, (64, 32), 1, &mut shapes);
/// painter.fill(Rect::new(4, 4, 56, 24), 8, Rgba::opaque(0x35, 0x84, 0xe4));
/// assert_ne!(pixels[16 * 64 + 32], 0);
/// ```
#[derive(Default)]
pub struct Shapes {
    masks: HashMap<ShapeKey, Mask>,
    glyphs: HashMap<(usize, Discriminant<IconKind>), Icon>,
}

impl Shapes {
    /// Coverage of a `width` x `height` rounded rectangle, or of a ring `ring`
    /// pixels wide inside it.
    pub(crate) fn rounded(&mut self, width: i32, height: i32, radius: i32, ring: i32) -> &Mask {
        let key = ShapeKey {
            width,
            height,
            radius,
            ring,
        };

        if !self.masks.contains_key(&key) && self.masks.len() >= MASK_CACHE {
            self.masks.clear();
        }

        self.masks.entry(key).or_insert_with(|| {
            let mut path = Path::new();

            path.rounded_rect(0., 0., width as f32, height as f32, [radius as f32; 4]);

            if ring > 0 {
                let inner = (radius - ring).max(0) as f32;

                path.rounded_rect(
                    ring as f32,
                    ring as f32,
                    (width - 2 * ring) as f32,
                    (height - 2 * ring) as f32,
                    [inner; 4],
                );
            }

            let mut mask = Mask::new(width as usize, height as usize);

            mask.fill(&path, FillRule::EvenOdd);

            mask
        })
    }

    /// Renderer for glyph `kind` in caller slot `slot`. Each slot keeps one
    /// renderer per icon kind, so a level change (`Wifi(1)` to `Wifi(2)`)
    /// redraws but switching kinds does not.
    pub(crate) fn glyph(&mut self, slot: usize, kind: IconKind) -> &mut Icon {
        let key = (slot, std::mem::discriminant(&kind));

        if !self.glyphs.contains_key(&key) && self.glyphs.len() >= GLYPH_CACHE {
            self.glyphs.clear();
        }

        self.glyphs.entry(key).or_default()
    }
}
