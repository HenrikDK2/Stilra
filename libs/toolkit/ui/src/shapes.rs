//! Retained rasterizations a surface keeps across frames.

use std::{collections::HashMap, mem::Discriminant};
use stilra_raster::{Cap, FillRule, Icon, IconKind, Mask, Path};

use crate::Rect;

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
/// ```text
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
    frost: Option<Vec<(crate::Rect, i32)>>,
    masks: HashMap<ShapeKey, Mask>,
    stacked: HashMap<([Rect; 3], i32, i32), Mask>,
    arcs: HashMap<(i32, i32, u16), Mask>,
    glyphs: HashMap<(usize, Discriminant<IconKind>), Icon>,
    #[cfg(feature = "icons")]
    file_symbols: Option<stilra_icons::FileSymbols>,
    #[cfg(feature = "icons")]
    file_art: stilra_icons::FileArtCache,
}

impl Shapes {
    /// Begin collecting translucent surface shapes for this frame.
    pub fn begin_frost(&mut self, supported: bool) {
        if supported {
            self.frost.get_or_insert_with(Vec::new).clear();
        } else {
            self.frost = None;
        }
    }

    pub(crate) fn frost_shape(&mut self, area: crate::Rect, radius: i32) -> bool {
        let Some(shapes) = &mut self.frost else {
            return false;
        };

        let shape = (area, radius);

        if !area.is_empty() && !shapes.contains(&shape) {
            shapes.push(shape);
        }

        true
    }

    /// Logical rounded glass shapes collected while painting.
    pub fn frost_shapes(&self) -> &[(crate::Rect, i32)] {
        self.frost.as_deref().unwrap_or_default()
    }

    /// Enables theme artwork for file icons on this surface.
    #[cfg(feature = "icons")]
    pub fn set_file_symbols(&mut self, symbols: stilra_icons::FileSymbols) {
        self.file_symbols = Some(symbols);
    }

    /// Adds themed artwork without replacing existing sizes.
    #[cfg(feature = "icons")]
    pub fn add_file_symbols(&mut self, symbols: stilra_icons::FileSymbols) {
        if let Some(loaded) = &mut self.file_symbols {
            loaded.extend(symbols);
        } else {
            self.set_file_symbols(symbols);
        }
    }

    /// Adds per-type theme artwork loaded on a worker, evicting the oldest
    /// beyond the cache bound.
    #[cfg(feature = "icons")]
    pub fn add_file_art(&mut self, art: stilra_icons::FileArt) {
        self.file_art.insert(art);
    }

    #[cfg(feature = "icons")]
    pub(crate) fn paint_file_art(
        &mut self,
        canvas: &mut stilra_raster::Canvas<'_>,
        name: &str,
        area: stilra_raster::Rect,
    ) -> bool {
        let Some((side, pixels)) = self.file_art.image(name, area.width) else {
            return false;
        };

        let mask = Self::rounded_mask(&mut self.masks, area.width as i32, area.height as i32, 0, 0);
        canvas.blit_masked(pixels, (side, side), area, mask);
        true
    }

    #[cfg(feature = "icons")]
    pub(crate) fn paint_file_symbol(
        &mut self,
        canvas: &mut stilra_raster::Canvas<'_>,
        kind: IconKind,
        area: stilra_raster::Rect,
    ) -> bool {
        let Some((side, pixels)) = self
            .file_symbols
            .as_ref()
            .and_then(|icons| icons.image_at(kind, area.width))
        else {
            return false;
        };

        let mask = Self::rounded_mask(&mut self.masks, area.width as i32, area.height as i32, 0, 0);
        canvas.blit_masked(pixels, (side, side), area, mask);
        true
    }

    /// Coverage of a `width` x `height` rounded rectangle, or of a ring `ring`
    /// pixels wide inside it.
    pub(crate) fn rounded(&mut self, width: i32, height: i32, radius: i32, ring: i32) -> &Mask {
        Self::rounded_mask(&mut self.masks, width, height, radius, ring)
    }

    pub(crate) fn stacked(
        &mut self,
        rows: [Rect; 3],
        bounds: Rect,
        radius: i32,
        ring: i32,
    ) -> &Mask {
        let key = (rows, radius, ring);

        if self.stacked.len() >= 24 && !self.stacked.contains_key(&key) {
            self.stacked.clear();
        }

        self.stacked.entry(key).or_insert_with(|| {
            let size = (bounds.width as usize, bounds.height as usize);
            let mut mask = Mask::new(size.0, size.1);
            Self::stacked_fill(&mut mask, rows, radius, 0);

            if ring > 0 {
                let mut inside = Mask::new(size.0, size.1);
                Self::stacked_fill(&mut inside, rows, radius, ring);

                for (outer, inner) in mask.pixels.iter_mut().zip(inside.pixels) {
                    *outer = outer.saturating_sub(inner);
                }
            }

            mask.release_scratch();
            mask
        })
    }

    fn stacked_fill(mask: &mut Mask, rows: [Rect; 3], radius: i32, inset: i32) {
        let mut path = Path::new();
        let corner = (radius - inset).max(0) as f32;

        for row in rows {
            let row = row.inset(inset);
            path.rounded_rect(
                row.x as f32,
                row.y as f32,
                row.width as f32,
                row.height as f32,
                [corner; 4],
            );
        }

        mask.fill(&path, FillRule::NonZero);
    }

    fn rounded_mask(
        masks: &mut HashMap<ShapeKey, Mask>,
        width: i32,
        height: i32,
        radius: i32,
        ring: i32,
    ) -> &Mask {
        let key = ShapeKey {
            width,
            height,
            radius,
            ring,
        };

        if !masks.contains_key(&key) && masks.len() >= MASK_CACHE {
            masks.clear();
        }

        masks.entry(key).or_insert_with(|| {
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
            mask.release_scratch();
            mask
        })
    }

    /// Coverage of a ring `width` pixels wide in a `size` square, filled clockwise
    /// from the top for `percent` (0..=100) of the turn.
    pub(crate) fn arc(&mut self, size: i32, width: i32, percent: u16) -> &Mask {
        let key = (size, width, percent);

        if !self.arcs.contains_key(&key) && self.arcs.len() >= MASK_CACHE {
            self.arcs.clear();
        }

        self.arcs.entry(key).or_insert_with(|| {
            let center = size as f32 / 2.;
            let radius = center - width as f32 / 2.;
            let sweep = std::f32::consts::TAU * f32::from(percent) / 100.;
            let steps = (percent as usize * 64 / 100).max(2);
            let mut path = Path::new();

            for step in 0..=steps {
                let angle = sweep * step as f32 / steps as f32 - std::f32::consts::FRAC_PI_2;
                let x = center + radius * angle.cos();
                let y = center + radius * angle.sin();

                if step == 0 {
                    path.move_to(x, y);
                } else {
                    path.line_to(x, y);
                }
            }

            let mut mask = Mask::new(size as usize, size as usize);

            mask.stroke(&path, width as f32, Cap::Butt);
            mask.release_scratch();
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

#[cfg(test)]
mod rectangles;
