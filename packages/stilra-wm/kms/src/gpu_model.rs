//! Simulated GPU completion time per frame for the simulated display (`--kms-fake clock`):
//! a seeded sampler over a built-in profile, a distribution file or measured GPU work.

mod parse;
#[cfg(test)]
mod tests;

use std::io;

/// Built-in profiles, as fractions of the refresh period: (percentile, fraction) points.
const UNDER: &[(f64, f64)] = &[(0.0, 0.08), (0.5, 0.12), (0.99, 0.16), (1.0, 0.18)];
const NEAR: &[(f64, f64)] = &[
    (0.0, 0.45),
    (0.5, 0.6),
    (0.9, 0.66),
    (0.99, 0.72),
    (1.0, 0.8),
];
/// Bursty: `UNDER` frames with a burst of `BURST_LEN` frames at 1.2-1.6 periods every
/// `BURST_EVERY` frames.
const BURST: &[(f64, f64)] = &[(0.0, 1.2), (1.0, 1.6)];
const BURST_EVERY: u64 = 120;
const BURST_LEN: u64 = 6;

/// The names `GpuModel::new` accepts besides a file path.
pub const NAMES: &str = "under, near, bursty, fixed:MS, counters[:SCALE] or a distribution file";

enum Kind {
    /// Inverse CDF: sorted (percentile in 0..=1, nanoseconds) points, linearly interpolated.
    Percentiles(Vec<(f64, u64)>),
    /// One duration per frame, repeated.
    Trace(Vec<u64>),
    Bursty {
        base: Vec<(f64, u64)>,
        burst: Vec<(f64, u64)>,
    },
    /// The frame's measured GPU work (nanoseconds of render fence time today) times a scale.
    Counters { scale: f64 },
}

/// A seeded per-frame GPU time sampler. The same spec, seed and period give the same sequence.
pub struct GpuModel {
    kind: Kind,
    state: u64,
    frame: u64,
}

impl GpuModel {
    /// `spec` is a built-in name, `fixed:MS`, `counters[:SCALE]` or a distribution file path;
    /// built-in profiles scale with `period_ns`.
    pub fn new(spec: &str, seed: u64, period_ns: u64) -> io::Result<Self> {
        let scaled = |points: &[(f64, f64)]| -> Vec<(f64, u64)> {
            points
                .iter()
                .map(|&(p, fraction)| (p, (fraction * period_ns as f64) as u64))
                .collect()
        };
        let kind = match spec.split_once(':').unwrap_or((spec, "")) {
            ("under", "") => Kind::Percentiles(scaled(UNDER)),
            ("near", "") => Kind::Percentiles(scaled(NEAR)),
            ("bursty", "") => Kind::Bursty {
                base: scaled(UNDER),
                burst: scaled(BURST),
            },
            ("fixed", ms) => Kind::Trace(vec![parse::millis(ms)?]),
            ("counters", scale) => Kind::Counters {
                scale: if scale.is_empty() {
                    1.0
                } else {
                    parse::number(scale)?
                },
            },
            _ => parse::file(std::path::Path::new(spec))?,
        };

        Ok(Self {
            kind,
            state: seed,
            frame: 0,
        })
    }

    /// GPU time of the next frame. `work` is the frame's measured GPU work in nanoseconds, when
    /// known; only the `counters` model uses it, and gives `None` without it.
    pub fn next(&mut self, work: Option<u64>) -> Option<u64> {
        let frame = self.frame;
        self.frame += 1;
        let uniform = self.uniform();

        match &self.kind {
            Kind::Percentiles(points) => Some(inverse(points, uniform)),
            Kind::Trace(values) => Some(values[(frame % values.len() as u64) as usize]),
            Kind::Bursty { base, burst } => {
                Some(if frame % BURST_EVERY >= BURST_EVERY - BURST_LEN {
                    inverse(burst, uniform)
                } else {
                    inverse(base, uniform)
                })
            }
            Kind::Counters { scale } => work.map(|ns| (ns as f64 * scale) as u64),
        }
    }

    /// SplitMix64 in [0, 1).
    fn uniform(&mut self) -> f64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) as f64 / (u64::MAX as f64 + 1.0)
    }
}

/// Linear interpolation of the inverse CDF at `quantile`; points are sorted by percentile.
fn inverse(points: &[(f64, u64)], quantile: f64) -> u64 {
    let after = points.partition_point(|&(p, _)| p <= quantile);
    match (after.checked_sub(1).map(|i| points[i]), points.get(after)) {
        (Some((p0, v0)), Some(&(p1, v1))) if p1 > p0 => {
            let t = (quantile - p0) / (p1 - p0);
            (v0 as f64 + t * (v1 as f64 - v0 as f64)) as u64
        }
        (Some((_, value)), _) | (None, Some(&(_, value))) => value,
        (None, None) => 0,
    }
}
