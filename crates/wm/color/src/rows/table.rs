//! Piecewise-linear lookup over positive f32 light values, binned by float bits.

// Positive IEEE floats, ten mantissa bits per exponent. Collapse the tail below
// 2^-32 nits into a linear segment to zero.
const SHIFT: u32 = 13;
const BASE: u32 = (127 - 32) << 10;

/// Samples of a function at every bin start from 2^-32 up to one bin past `max`.
pub(super) struct Table {
    /// Sample `index` holds the function at `f32::from_bits((BASE + index) << SHIFT)`.
    pub(super) values: Vec<f32>,
}

impl Table {
    pub(super) fn new(max: f32, function: impl Fn(f32) -> f32) -> Self {
        let last = (max.to_bits() >> SHIFT).max(BASE) + 1;
        Self {
            values: (BASE..=last)
                .map(|bin| function(f32::from_bits(bin << SHIFT)))
                .collect(),
        }
    }

    /// Interpolates linearly within a bin; clamps above the last bin.
    pub(super) fn get(&self, x: f32) -> f32 {
        let bits = x.max(0.).to_bits();
        let bin = bits >> SHIFT;

        if bin < BASE {
            return self.values[0] * (x.max(0.) / f32::from_bits(BASE << SHIFT));
        }

        let i = ((bin - BASE) as usize).min(self.values.len() - 2);
        let frac = (bits & ((1 << SHIFT) - 1)) as f32 / (1 << SHIFT) as f32;

        self.values[i] + frac * (self.values[i + 1] - self.values[i])
    }
}
