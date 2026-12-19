//! Per-surface buffer scale, buffer transform and viewport state, and the
//! physical size a committed buffer is drawn at.

use super::Scale;
use wm_core::layout::Rect;

/// Damage covering any buffer; importers clip it to the buffer size.
pub const WHOLE_BUFFER: Rect = Rect {
    x: 0,
    y: 0,
    w: 1 << 16,
    h: 1 << 16,
};

/// `wl_output.transform` value; 0 is normal, 4..=7 are flipped.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Transform(pub u32);

impl Transform {
    pub fn is_normal(self) -> bool {
        self.0 == 0
    }

    /// Transforms rotating by 90 or 270 degrees swap width and height.
    pub fn swaps_axes(self) -> bool {
        self.0 % 2 == 1
    }

    /// Buffer pixels behind `rect` of the oriented image of size `oriented`.
    /// Matches the pixel mapping the resampler reads through.
    pub fn to_buffer(self, rect: Rect, oriented: (i32, i32)) -> Rect {
        let (right, bottom) = (oriented.0 - 1, oriented.1 - 1);
        let map = |x: i32, y: i32| match self.0 {
            1 => (bottom - y, x),
            2 => (right - x, bottom - y),
            3 => (y, right - x),
            4 => (right - x, y),
            5 => (bottom - y, right - x),
            6 => (x, bottom - y),
            7 => (y, x),
            _ => (x, y),
        };

        let first = map(rect.x, rect.y);
        let last = map(rect.x + rect.w - 1, rect.y + rect.h - 1);
        let (left, top) = (first.0.min(last.0), first.1.min(last.1));

        Rect::new(
            left,
            top,
            first.0.max(last.0) - left + 1,
            first.1.max(last.1) - top + 1,
        )
    }
}

/// Double-buffered surface geometry requests, applied on commit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geometry {
    pub buffer_scale: i32,
    pub transform: Transform,
    /// Viewport source rect `(x, y, w, h)` in surface-scaled buffer coordinates.
    pub source: Option<[f64; 4]>,
    /// Viewport destination size in logical units.
    pub destination: Option<(i32, i32)>,
}

impl Default for Geometry {
    fn default() -> Self {
        Self {
            buffer_scale: 1,
            transform: Transform::default(),
            source: None,
            destination: None,
        }
    }
}

/// Why a committed buffer cannot be used with the committed geometry.
#[derive(Debug, PartialEq, Eq)]
pub enum Invalid {
    /// Buffer size is not a multiple of the buffer scale.
    BufferSize,
    /// Viewport source without destination has a fractional size.
    SourceSize,
    /// Viewport source reaches outside the buffer.
    OutOfBuffer,
    /// The surface would cover more physical pixels per side than we keep.
    TooLarge,
}

/// Largest viewport destination side in logical units.
pub const MAX_DESTINATION: i32 = 1 << 14;

/// Largest physical side a placed surface may cover.
const MAX_PHYSICAL: i32 = 1 << 15;

/// Absorbs f64 rounding of damage edges that fall exactly on a buffer pixel boundary.
const EPSILON: f64 = 1e-6;

/// How a buffer reaches the frame: its crop in buffer pixels and the
/// physical size it covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    /// Logical surface size, as clients and layout see it.
    pub logical: (i32, i32),
    /// Physical pixels the surface covers on the output.
    pub physical: (i32, i32),
    /// Crop of the buffer `(x, y, w, h)` in buffer pixels (normal transform).
    pub crop: (i32, i32, i32, i32),
    pub transform: Transform,
}

impl Placement {
    /// Plain 1:1 copy: full buffer, no transform, same size on the output.
    pub fn is_identity(&self, buffer: (i32, i32)) -> bool {
        self.transform.is_normal()
            && self.crop == (0, 0, buffer.0, buffer.1)
            && self.physical == buffer
    }

    /// Physical area a buffer damage rect can change, widened for rounding
    /// and filtering. Transformed buffers damage everything.
    pub fn physical_damage(&self, rect: Rect) -> Rect {
        let (width, height) = self.physical;
        let (crop_x, crop_y, crop_w, crop_h) = self.crop;

        if !self.transform.is_normal() || crop_w <= 0 || crop_h <= 0 {
            return Rect::new(0, 0, width, height);
        }

        let map = |value: i32, start: i32, length: i32, target: i32| {
            (i64::from(value) - i64::from(start)) * i64::from(target) / i64::from(length)
        };

        let left = map(rect.x, crop_x, crop_w, width) - 1;
        let top = map(rect.y, crop_y, crop_h, height) - 1;
        let right = map(rect.x.saturating_add(rect.w), crop_x, crop_w, width) + 2;
        let bottom = map(rect.y.saturating_add(rect.h), crop_y, crop_h, height) + 2;

        let left = left.clamp(0, i64::from(width)) as i32;
        let top = top.clamp(0, i64::from(height)) as i32;
        let right = right.clamp(0, i64::from(width)) as i32;
        let bottom = bottom.clamp(0, i64::from(height)) as i32;

        Rect::new(left, top, right - left, bottom - top)
    }
}

impl Geometry {
    /// Whether surface damage must wait for the commit's buffer to become buffer
    /// pixels: a viewport or transform is involved.
    pub fn defers_damage(&self) -> bool {
        self.source.is_some() || self.destination.is_some() || !self.transform.is_normal()
    }

    /// Maps surface-coordinate damage to the buffer pixels it can change, through
    /// buffer scale, viewport crop and scale, and buffer transform. Edges round
    /// outward, so a fractional edge never leaves a changed pixel undamaged.
    /// `None` when the geometry does not fit `buffer`.
    pub fn viewport_damage(&self, damage: Rect, buffer: (i32, i32)) -> Option<Rect> {
        let factor = self.buffer_scale.max(1);

        if buffer.0 <= 0 || buffer.1 <= 0 || buffer.0 % factor != 0 || buffer.1 % factor != 0 {
            return None;
        }

        let (oriented_w, oriented_h) = if self.transform.swaps_axes() {
            (buffer.1, buffer.0)
        } else {
            buffer
        };
        let whole = [
            0.,
            0.,
            f64::from(oriented_w / factor),
            f64::from(oriented_h / factor),
        ];
        let [source_x, source_y, source_w, source_h] = self.source.unwrap_or(whole);

        let (width, height) = match self.destination {
            Some(size) => size,
            None if source_w.fract() == 0. && source_h.fract() == 0. => {
                (source_w as i32, source_h as i32)
            }
            None => return None,
        };

        if width <= 0 || height <= 0 || source_w <= 0. || source_h <= 0. {
            return None;
        }

        let damage = damage.clip(Rect::new(0, 0, width, height));

        if damage.w == 0 || damage.h == 0 {
            return Some(damage);
        }

        // Pixels of the oriented buffer.
        let edge = |value: i32, start: f64, length: f64, logical: i32, limit: i32, up: bool| {
            let at = (start + f64::from(value) * length / f64::from(logical)) * f64::from(factor);
            let nearest = at.round();

            let pixel = if (at - nearest).abs() < EPSILON {
                nearest
            } else if up {
                at.ceil()
            } else {
                at.floor()
            };

            (pixel as i32).clamp(0, limit)
        };

        let left = edge(damage.x, source_x, source_w, width, oriented_w, false);
        let top = edge(damage.y, source_y, source_h, height, oriented_h, false);
        let right = edge(
            damage.x + damage.w,
            source_x,
            source_w,
            width,
            oriented_w,
            true,
        );
        let bottom = edge(
            damage.y + damage.h,
            source_y,
            source_h,
            height,
            oriented_h,
            true,
        );

        if right <= left || bottom <= top {
            return Some(Rect::new(0, 0, 0, 0));
        }

        Some(self.transform.to_buffer(
            Rect::new(left, top, right - left, bottom - top),
            (oriented_w, oriented_h),
        ))
    }

    /// Surface-coordinate damage in buffer pixels for a plain buffer scale; see
    /// `defers_damage` for the other geometries.
    pub fn surface_damage_to_buffer(&self, damage: Rect) -> Rect {
        let factor = self.buffer_scale.max(1);
        let grow = |value: i32| value.saturating_mul(factor);

        Rect::new(
            grow(damage.x),
            grow(damage.y),
            grow(damage.w),
            grow(damage.h),
        )
    }

    /// Where a `buffer`-sized buffer goes on an output at `scale`.
    pub fn place(&self, buffer: (i32, i32), scale: Scale) -> Result<Placement, Invalid> {
        let factor = self.buffer_scale.max(1);

        if buffer.0 % factor != 0 || buffer.1 % factor != 0 {
            return Err(Invalid::BufferSize);
        }

        // Buffer size after transform, in surface-scaled buffer coordinates.
        let (oriented_w, oriented_h) = if self.transform.swaps_axes() {
            (buffer.1, buffer.0)
        } else {
            buffer
        };
        let surface_w = f64::from(oriented_w / factor);
        let surface_h = f64::from(oriented_h / factor);

        let source = self.source.unwrap_or([0., 0., surface_w, surface_h]);
        let [source_x, source_y, source_w, source_h] = source;

        if source_x + source_w > surface_w || source_y + source_h > surface_h {
            return Err(Invalid::OutOfBuffer);
        }

        let logical = match (self.destination, self.source) {
            (Some(size), _) => size,
            (None, Some(_)) if source_w.fract() != 0. || source_h.fract() != 0. => {
                return Err(Invalid::SourceSize);
            }
            (None, _) => (source_w as i32, source_h as i32),
        };

        // Crop back into buffer pixels; only normal transforms crop exactly,
        // others crop the oriented rect and the resampler applies the turn.
        let to_buffer = |value: f64| (value * f64::from(factor)).round() as i32;
        let crop_w = to_buffer(source_w).clamp(1, oriented_w.max(1));
        let crop_h = to_buffer(source_h).clamp(1, oriented_h.max(1));
        let crop_x = to_buffer(source_x).clamp(0, (oriented_w - crop_w).max(0));
        let crop_y = to_buffer(source_y).clamp(0, (oriented_h - crop_h).max(0));
        let crop = (crop_x, crop_y, crop_w, crop_h);

        let physical = scale.size_to_physical(logical);

        if logical.0.max(logical.1) > MAX_DESTINATION || physical.0.max(physical.1) > MAX_PHYSICAL {
            return Err(Invalid::TooLarge);
        }

        Ok(Placement {
            logical,
            physical,
            crop,
            transform: self.transform,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn covers(outer: Rect, x: i32, y: i32) -> bool {
        x >= outer.x && x < outer.x + outer.w && y >= outer.y && y < outer.y + outer.h
    }

    #[test]
    fn fractional_destination_damage_never_misses_a_touched_pixel() {
        // 7x5 buffer shown at 4x3 logical: edges fall inside buffer pixels.
        let geometry = Geometry {
            destination: Some((4, 3)),
            ..Geometry::default()
        };

        for (x, y, w, h) in [(0, 0, 1, 1), (1, 1, 2, 1), (3, 2, 1, 1), (0, 0, 4, 3)] {
            let mapped = geometry
                .viewport_damage(Rect::new(x, y, w, h), (7, 5))
                .unwrap();

            for bx in 0..7 {
                for by in 0..5 {
                    // Buffer pixel (bx, by) spans these logical ranges.
                    let touches = bx * 4 < (x + w) * 7
                        && (bx + 1) * 4 > x * 7
                        && by * 3 < (y + h) * 5
                        && (by + 1) * 3 > y * 5;

                    assert!(!touches || covers(mapped, bx, by), "({bx},{by}) missed");
                }
            }
        }
    }

    #[test]
    fn rotated_and_cropped_damage_covers_the_pixels_it_shows() {
        // 6x4 buffer (4x6 once a 90/270 transform turns it) cropped at 1,1 size 2x3.
        for transform in 0..8 {
            let geometry = Geometry {
                transform: Transform(transform),
                source: Some([1., 1., 2., 3.]),
                ..Geometry::default()
            };

            let swapped = Transform(transform).swaps_axes();
            let (oriented_w, oriented_h) = if swapped { (4, 6) } else { (6, 4) };
            let (right, bottom) = (oriented_w - 1, oriented_h - 1);
            let mapped = geometry
                .viewport_damage(Rect::new(0, 1, 2, 1), (6, 4))
                .unwrap();

            // Oriented pixels (1..3, 2) are the damage; check where they sit.
            for x in 1..3 {
                let (bx, by) = match transform {
                    1 => (bottom - 2, x),
                    2 => (right - x, bottom - 2),
                    3 => (2, right - x),
                    4 => (right - x, 2),
                    5 => (bottom - 2, right - x),
                    6 => (x, bottom - 2),
                    7 => (2, x),
                    _ => (x, 2),
                };

                assert!(covers(mapped, bx, by), "transform {transform}: ({bx},{by})");
            }
        }
    }

    #[test]
    fn huge_destination_is_rejected() {
        let geometry = Geometry {
            destination: Some((i32::MAX, i32::MAX)),
            ..Geometry::default()
        };

        assert_eq!(
            geometry.place((1, 1), Scale::ONE).err(),
            Some(Invalid::TooLarge)
        );

        let geometry = Geometry {
            destination: Some((MAX_DESTINATION, 1)),
            ..Geometry::default()
        };

        assert!(geometry.place((1, 1), Scale::ONE).is_ok());
    }

    #[test]
    fn sub_half_texel_source_crop_is_at_least_one_pixel() {
        let geometry = Geometry {
            source: Some([3.75, 3.75, 0.25, 0.25]),
            destination: Some((4, 4)),
            ..Geometry::default()
        };

        let placement = geometry.place((4, 4), Scale::ONE).unwrap();
        assert_eq!(placement.crop.2, 1);
        assert_eq!(placement.crop.3, 1);
        assert!(placement.crop.0 + placement.crop.2 <= 4);
        assert!(placement.crop.1 + placement.crop.3 <= 4);
    }
}
