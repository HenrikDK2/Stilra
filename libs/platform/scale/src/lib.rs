//! Fractional output scale: the one logical <-> physical pixel conversion.
//!
//! The Wayland `wp_fractional_scale_v1` protocol sends the scale as a numerator over 120.
//! [`Scale`] keeps that integer, so 1.25 and 1.5 are exact and every component rounds
//! the same way: a buffer is `round(logical * scale)` pixels on each axis.
//!
//! ```text
//! use stilra_scale::Scale;
//!
//! let scale = Scale::from_units(180);
//!
//! assert_eq!(scale.factor(), 1.5);
//! assert_eq!(scale.physical(101), 152);
//! assert_eq!(scale.physical_span(3, 5), (5, 7));
//! assert_eq!(scale.logical_ceil(152), 102);
//! assert_eq!(scale.ceil(), 2);
//! assert_eq!(Scale::from_integer(2).units(), 240);
//! assert!(Scale::ONE.is_integer());
//! ```

#![forbid(unsafe_code)]

mod rect;
mod region;
mod transform;
pub use rect::{Rect, Remainder};
pub use region::Region;
pub use transform::Transform;

/// Units per 1.0, as in `wp_fractional_scale_v1`.
pub const UNITS_PER_ONE: u32 = 120;

/// Smallest accepted scale in units: 0.5, so positive logical lengths never round to 0.
const MIN_UNITS: u32 = UNITS_PER_ONE / 2;

/// Largest accepted scale in units: 16.0.
const MAX_UNITS: u32 = 16 * UNITS_PER_ONE;

/// Output scale in 1/120 units; never zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Scale(u32);

impl Default for Scale {
    fn default() -> Self {
        Self::ONE
    }
}

/// An integer buffer scale, so call sites may pass `2` for 2.0.
impl From<i32> for Scale {
    fn from(scale: i32) -> Self {
        Self::from_integer(scale)
    }
}

impl Scale {
    /// No scaling.
    pub const ONE: Self = Self(UNITS_PER_ONE);

    /// From the protocol numerator; zero falls back to 1.0 and absurd values are clamped into range.
    pub const fn from_units(units: u32) -> Self {
        if units == 0 {
            return Self::ONE;
        }
        let units = if units < MIN_UNITS { MIN_UNITS } else { units };

        Self(if units > MAX_UNITS { MAX_UNITS } else { units })
    }

    /// From an integer buffer scale such as `wl_output.scale`; below 1 becomes 1.
    pub const fn from_integer(scale: i32) -> Self {
        let scale = if scale < 1 { 1 } else { scale as u32 };

        Self::from_units(scale.saturating_mul(UNITS_PER_ONE))
    }

    /// The protocol numerator over 120.
    pub const fn units(self) -> u32 {
        self.0
    }

    pub fn factor(self) -> f32 {
        self.0 as f32 / UNITS_PER_ONE as f32
    }

    /// True for 1.0, 2.0, 3.0 and so on.
    pub const fn is_integer(self) -> bool {
        self.0.is_multiple_of(UNITS_PER_ONE)
    }

    /// Smallest integer scale not below this one: the buffer scale for a
    /// compositor without fractional scale.
    pub const fn ceil(self) -> i32 {
        self.0.div_ceil(UNITS_PER_ONE) as i32
    }

    /// Logical length to physical pixels, rounded half up; saturating.
    pub const fn physical(self, logical: i32) -> i32 {
        let half = UNITS_PER_ONE as i64 / 2;
        let value = (logical as i64 * self.0 as i64 + half).div_euclid(UNITS_PER_ONE as i64);

        clamp_i32(value)
    }

    /// Logical length rounded up to allocate a complete physical buffer.
    pub const fn physical_ceil(self, logical: i32) -> i32 {
        let units = UNITS_PER_ONE as i64;
        let value = (logical as i64 * self.0 as i64 + units - 1).div_euclid(units);

        clamp_i32(value)
    }

    /// A span at logical `start` of logical `length` as physical `(start, length)`.
    /// Both edges round, so neighbours that touch in logical space still touch.
    pub const fn physical_span(self, start: i32, length: i32) -> (i32, i32) {
        let near = self.physical(start);
        let far = self.physical(start.saturating_add(length));

        (near, far.saturating_sub(near))
    }

    /// Clip a logical span to an output and map it to physical pixels.
    /// The logical far edge always maps to the actual physical far edge.
    ///
    /// ```text
    /// use stilra_scale::Scale;
    ///
    /// let scale = Scale::from_units(180);
    /// assert_eq!(scale.crop_span(99, 5, (101, 151)), Some((149, 2)));
    /// ```
    pub fn crop_span(
        self,
        start: i32,
        length: i32,
        (logical, physical): (i32, i32),
    ) -> Option<(i32, i32)> {
        let near = start.clamp(0, logical.max(0));
        let far = start.saturating_add(length).min(logical);

        if far <= near {
            return None;
        }

        let near = self.physical(near);

        let far = if far == logical {
            physical
        } else {
            self.physical(far).min(physical)
        };

        (near < far).then_some((near, far.saturating_sub(near)))
    }

    /// Physical pixels back to logical, rounded up: the smallest logical length covering them.
    pub const fn logical_ceil(self, physical: i32) -> i32 {
        let units = self.0 as i64;
        let value = (physical as i64 * UNITS_PER_ONE as i64 + units - 1).div_euclid(units);

        clamp_i32(value)
    }
}

const fn clamp_i32(value: i64) -> i32 {
    if value > i32::MAX as i64 {
        i32::MAX
    } else if value < i32::MIN as i64 {
        i32::MIN
    } else {
        value as i32
    }
}
