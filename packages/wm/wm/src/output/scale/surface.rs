//! Per-surface buffer scale, buffer transform and viewport state, and the
//! physical size a committed buffer is drawn at.

use super::Scale;
use wm_core::layout::Rect;

/// Damage covering any buffer; importers clip it to the buffer size.
pub(crate) const WHOLE_BUFFER: Rect = Rect {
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
pub(crate) const MAX_DESTINATION: i32 = 1 << 14;

/// Largest physical side a placed surface may cover.
const MAX_PHYSICAL: i32 = 1 << 15;

#[cfg(test)]
mod tests {
    use super::*;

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
}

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
    /// Maps damage through a destination-only viewport. Outward rounding
    /// includes every buffer pixel touched by fractional destination edges.
    pub fn viewport_damage(&self, damage: Rect, buffer: (i32, i32)) -> Option<Rect> {
        let (width, height) = self.destination?;

        if self.source.is_some() || !self.transform.is_normal() || buffer.0 <= 0 || buffer.1 <= 0 {
            return None;
        }

        let damage = damage.clip(Rect::new(0, 0, width, height));

        if damage.w == 0 || damage.h == 0 {
            return Some(damage);
        }

        let edge = |value, pixels, logical, ceil| {
            let numerator = i64::from(value) * i64::from(pixels);
            let divisor = i64::from(logical);
            let bias = if ceil { divisor - 1 } else { 0 };
            ((numerator + bias) / divisor) as i32
        };

        let left = edge(damage.x, buffer.0, width, false);
        let top = edge(damage.y, buffer.1, height, false);
        let right = edge(damage.x + damage.w, buffer.0, width, true);
        let bottom = edge(damage.y + damage.h, buffer.1, height, true);

        Some(Rect::new(left, top, right - left, bottom - top))
    }

    /// Surface-coordinate damage in buffer pixels. Exact for plain buffer
    /// scales; viewports and transforms damage the whole buffer.
    pub fn surface_damage_to_buffer(&self, damage: Rect) -> Rect {
        if self.source.is_some() || self.destination.is_some() || !self.transform.is_normal() {
            return WHOLE_BUFFER;
        }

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
        let crop = (
            to_buffer(source_x),
            to_buffer(source_y),
            to_buffer(source_w),
            to_buffer(source_h),
        );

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
