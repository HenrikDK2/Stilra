//! Retained rasterizations a surface keeps across frames.

use std::{collections::HashMap, mem::Discriminant};
use stilra_raster::{Cap, FillRule, Icon, IconKind, Mask, Path};

use crate::Rect;

pub mod cache;
use cache::{Coverage, MaskCache, MaskKey};

/// Glyph icon renderers kept; past this the cache restarts.
const GLYPH_CACHE: usize = 256;

/// Per-surface cache of rounded-rectangle coverage and glyph icon rasters, so
/// repainting a widget reuses its masks. Keep one per surface and pass it to
/// [`crate::Painter::new`] each frame.
/// Rounded, stacked and arc coverage shares an 8 MiB least-recently-used budget;
/// larger masks live only for their current paint. Glyph and file icons are separate.
///
/// ```text
/// use stilra_ui_core_paint::{Painter, Rect, Rgba, Shapes};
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
    masks: MaskCache,
    glyphs: HashMap<(usize, Discriminant<IconKind>), Icon>,
    #[cfg(feature = "icons")]
    file_symbols: Option<stilra_icons_themes::FileSymbols>,
    #[cfg(feature = "icons")]
    file_art: stilra_icons_themes::FileArtCache,
}

impl Shapes {
    /// Retained coverage bytes for rounded shapes, stacked panels and arcs.
    /// Glyphs, file icons and the active paint's temporary allocations are separate.
    pub fn mask_bytes(&self) -> usize {
        self.masks.bytes()
    }

    /// Reclaim cached rounded, stacked and arc coverage masks when idle or hidden.
    pub fn clear_masks(&mut self) {
        // PERF: drop up to 8 MiB of retained shape masks per surface on idle/hide/popup close.
        self.masks.clear();
    }

    /// Begin collecting translucent surface shapes for this frame.
    pub fn begin_frost(&mut self, supported: bool) {
        if supported {
            self.frost.get_or_insert_with(Vec::new).clear();
        } else {
            self.frost = None;
        }
    }

    /// Whether this frame collects glass shapes for the compositor's background effect.
    pub fn frosting(&self) -> bool {
        self.frost.is_some()
    }

    /// Add a glass shape as painting one would; false when this frame collects none.
    pub fn frost_shape(&mut self, area: crate::Rect, radius: i32) -> bool {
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
    pub fn set_file_symbols(&mut self, symbols: stilra_icons_themes::FileSymbols) {
        self.file_symbols = Some(symbols);
    }

    /// Adds themed artwork without replacing existing sizes.
    #[cfg(feature = "icons")]
    pub fn add_file_symbols(&mut self, symbols: stilra_icons_themes::FileSymbols) {
        if let Some(loaded) = &mut self.file_symbols {
            loaded.extend(symbols);
        } else {
            self.set_file_symbols(symbols);
        }
    }

    /// Adds per-type theme artwork loaded on a worker, evicting the oldest
    /// beyond the cache bound.
    #[cfg(feature = "icons")]
    pub fn add_file_art(&mut self, art: stilra_icons_themes::FileArt) {
        self.file_art.insert(art);
    }

    #[cfg(feature = "icons")]
    pub fn paint_file_art(
        &mut self,
        canvas: &mut stilra_raster::Canvas<'_>,
        name: &str,
        area: stilra_raster::Rect,
    ) -> bool {
        let Some((side, pixels)) = self.file_art.image(name, area.width) else {
            return false;
        };

        let mask = Self::rounded_mask(&mut self.masks, area.width as i32, area.height as i32, 0, 0);
        canvas.blit_masked(pixels, (side, side), area, &mask);
        true
    }

    #[cfg(feature = "icons")]
    pub fn paint_file_symbol(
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
        canvas.blit_masked(pixels, (side, side), area, &mask);
        true
    }

    /// Coverage of a `width` x `height` rounded rectangle without the middle columns and rows,
    /// which are fully covered. For [`stilra_raster::Canvas::composite_corners`].
    pub(crate) fn corners(&mut self, width: i32, height: i32, radius: i32) -> Coverage<'_> {
        let key = MaskKey::Corners {
            width,
            height,
            radius,
        };

        self.masks.get_or_insert_with(key, || {
            // Beyond that an edge need not lie on a pixel boundary in f32.
            let exact = width.max(height) <= 1 << 24;
            let drawn = radius.clamp(0, (width.min(height) + 1) / 2);
            let kept = if exact { drawn + 1 } else { i32::MAX };
            corners(width, height, radius, 0, kept)
        })
    }

    /// Coverage of a `width` x `height` rounded rectangle, or of a ring `ring`
    /// pixels wide inside it. For separable rings only the four corner squares
    /// are retained. The painter fills the straight spans at full coverage.
    pub fn rounded(&mut self, width: i32, height: i32, radius: i32, ring: i32) -> Coverage<'_> {
        Self::rounded_mask(&mut self.masks, width, height, radius, ring)
    }

    pub fn stacked(
        &mut self,
        rows: [Rect; 3],
        bounds: Rect,
        radius: i32,
        ring: i32,
    ) -> Coverage<'_> {
        let size = (bounds.width.max(0) as usize, bounds.height.max(0) as usize);
        let key = MaskKey::Stacked {
            size,
            rows,
            radius,
            ring,
        };

        self.masks.get_or_insert_with(key, || {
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
        masks: &mut MaskCache,
        width: i32,
        height: i32,
        radius: i32,
        ring: i32,
    ) -> Coverage<'_> {
        let key = MaskKey::Rounded {
            width,
            height,
            radius,
            ring,
        };

        masks.get_or_insert_with(key, || {
            let corner = radius.max(ring).saturating_add(1);
            let packed = pack_ring(width, height, corner, ring);
            let kept = if packed { corner } else { i32::MAX };
            corners(width, height, radius, ring, kept)
        })
    }

    /// Coverage of a ring `width` pixels wide in a `size` square, filled clockwise
    /// from the top for `percent` (0..=100) of the turn.
    pub fn arc(&mut self, size: i32, width: i32, percent: u16) -> Coverage<'_> {
        let key = MaskKey::Arc {
            size,
            width,
            percent,
        };

        self.masks.get_or_insert_with(key, || {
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
    pub fn glyph(&mut self, slot: usize, kind: IconKind) -> &mut Icon {
        let key = (slot, std::mem::discriminant(&kind));

        if !self.glyphs.contains_key(&key) && self.glyphs.len() >= GLYPH_CACHE {
            self.glyphs.clear();
        }

        self.glyphs.entry(key).or_default()
    }
}

/// Outside the corner squares both contours are pixel-aligned straight lines.
/// Only pack shapes at least twice as long as the square of corners.
pub fn pack_ring(width: i32, height: i32, corner: i32, ring: i32) -> bool {
    ring > 0
        && width.max(height) <= 1 << 24
        && width.min(height) > corner.saturating_mul(2)
        && width.max(height) >= corner.saturating_mul(4)
}

/// Coverage of a rounded rectangle, or of a ring `ring` pixels wide inside it, with at most
/// `corner` columns and rows from each side.
// Rasterize in the original coordinates: translating a Bézier curve before
// flattening can change rounding.
fn corners(width: i32, height: i32, radius: i32, ring: i32, corner: i32) -> Mask {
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

    let kept = |side: i32| side.min(corner.saturating_mul(2)) as usize;
    let mut mask = Mask::new(kept(width), kept(height));
    mask.fill_corners(&path, FillRule::EvenOdd, (width as usize, height as usize));
    mask.release_scratch();
    mask
}

#[cfg(test)]
mod rectangles;

#[cfg(test)]
mod cache_limits;
