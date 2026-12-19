//! Output scale: the only place that converts between logical units (what
//! clients and layout see) and physical pixels (buffers, render, damage).

mod bilinear;
pub mod border;
pub mod resample;
pub mod surface;

/// Output scale in 120ths, the unit of `wp_fractional_scale_v1`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scale(u32);

impl Default for Scale {
    fn default() -> Self {
        Self::ONE
    }
}

impl Scale {
    pub const ONE: Self = Self(120);

    /// Builds a scale from 120ths; zero falls back to 1.
    pub fn from_120(units: u32) -> Self {
        if units == 0 { Self::ONE } else { Self(units) }
    }

    /// Scale in 120ths, as sent by `wp_fractional_scale_v1.preferred_scale`.
    pub fn units_120(self) -> u32 {
        self.0
    }

    /// Integer scale advertised by `wl_output.scale`: the scale rounded up.
    pub fn integer_ceil(self) -> i32 {
        self.0.div_ceil(120) as i32
    }

    /// Scale as a float, for sampling ratios and trace text.
    pub fn factor(self) -> f64 {
        f64::from(self.0) / 120.
    }

    /// Logical length or coordinate to physical pixels, rounded to nearest.
    pub fn to_physical(self, logical: i32) -> i32 {
        round_div(i64::from(logical) * i64::from(self.0), 120)
    }

    /// Physical pixels to logical units, rounded to nearest.
    pub fn to_logical(self, physical: i32) -> i32 {
        round_div(i64::from(physical) * 120, i64::from(self.0))
    }

    /// Physical position to a fractional logical position (pointer motion).
    pub fn to_logical_f64(self, physical: f64) -> f64 {
        physical * 120. / f64::from(self.0)
    }

    /// Output point to surface-local logical coordinates, for a surface
    /// whose top-left corner sits at physical `origin`.
    pub fn local_point(self, (x, y): (f64, f64), origin: (i32, i32)) -> (f64, f64) {
        (
            self.to_logical_f64(x - f64::from(origin.0)),
            self.to_logical_f64(y - f64::from(origin.1)),
        )
    }

    /// Logical rect `(x, y, w, h)` to physical pixels. Each edge rounds on
    /// its own, so neighbouring rects keep sharing their edges.
    pub fn rect_to_physical(self, (x, y, w, h): (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
        let left = self.to_physical(x);
        let top = self.to_physical(y);
        let right = self.to_physical(x.saturating_add(w));
        let bottom = self.to_physical(y.saturating_add(h));

        (
            left,
            top,
            right.saturating_sub(left),
            bottom.saturating_sub(top),
        )
    }

    /// Physical extent to logical units, preserving positive extents as at least 1.
    fn extent_to_logical(self, physical: i32) -> i32 {
        let logical = self.to_logical(physical);
        if physical > 0 {
            logical.max(1)
        } else {
            logical
        }
    }

    /// Physical rect to logical units, each value rounded on its own.
    pub fn rect_to_logical(self, (x, y, w, h): (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
        (
            self.to_logical(x),
            self.to_logical(y),
            self.extent_to_logical(w),
            self.extent_to_logical(h),
        )
    }

    /// Physical size to logical size, both axes.
    pub fn size_to_logical(self, (w, h): (i32, i32)) -> (i32, i32) {
        (self.extent_to_logical(w), self.extent_to_logical(h))
    }

    /// Logical size to physical size, both axes.
    pub fn size_to_physical(self, (w, h): (i32, i32)) -> (i32, i32) {
        (self.to_physical(w), self.to_physical(h))
    }

    /// Text form for traces: `1`, `1.25`, `1.5`.
    pub fn label(self) -> String {
        let text = format!("{:.4}", self.factor());
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

/// Integer division rounding half away from zero.
fn round_div(numerator: i64, denominator: i64) -> i32 {
    let half = denominator / 2;

    let rounded = if numerator >= 0 {
        (numerator + half) / denominator
    } else {
        (numerator - half) / denominator
    };

    rounded.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extreme_rects_do_not_overflow() {
        let scale = Scale::from_120(180);
        let _ = scale.rect_to_physical((i32::MAX, i32::MAX, i32::MAX, i32::MAX));
        let _ = scale.rect_to_physical((i32::MIN, i32::MIN, i32::MIN, i32::MIN));
        assert_eq!(scale.to_physical(i32::MAX), i32::MAX);
        assert_eq!(Scale::from_120(1).to_logical(i32::MAX), i32::MAX);
    }

    #[test]
    fn high_scale_positive_sizes_never_round_to_zero() {
        let scale = Scale::from_120(360); // 3x
        assert_eq!(scale.size_to_logical((1, 1)), (1, 1));
        assert_eq!(scale.size_to_logical((0, 0)), (0, 0));
        assert_eq!(scale.rect_to_logical((1, 1, 1, 1)), (0, 0, 1, 1));
    }
}
