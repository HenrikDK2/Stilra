//! Prepared display correction for packed SDR and PQ output.

use crate::{IccProfile, Transfer, Transform, pq_decode, pq_encode};
use std::sync::Arc;
use stilra_sys::color_lut::{Grid, SdrMatrix};

const PQ_CODES: usize = 1024;
const ENCODE_SIZE: usize = 16_384;
const CODE_SHIFT: u32 = SdrMatrix::CODE_SHIFT;
const BIN_SIZE: u32 = 1 << CODE_SHIFT;

/// Shared RGB correction grid with blue varying fastest.
///
/// ```
/// # use stilra_color::IccSdr;
/// # fn texture(icc: &IccSdr) {
/// let (edge, texels) = icc.grid().texels();
/// assert_eq!((edge as usize).pow(3), texels.len());
/// # }
/// ```
pub struct IccGrid(Grid);

impl IccGrid {
    fn new(profile: &IccProfile, hdr: bool, signals: &[f32]) -> Option<Arc<Self>> {
        let (side, nodes) = profile.lut_grid(hdr)?;
        let vertices = nodes.iter().map(|&[r, g, b]| [r, g, b, 0.]).collect();

        Some(Arc::new(Self(Grid::new(side, vertices, signals))))
    }

    /// Returns the grid edge and its RGBA32F texels.
    pub fn texels(&self) -> (u32, &[[f32; 4]]) {
        self.0.texels()
    }
}

/// Display calibration and LUT correction for opaque XRGB8888 output.
///
/// ```
/// # use stilra_color::{IccProfile, IccSdr, Transform};
/// # fn correct(profile: &IccProfile, transform: &Transform) {
/// if let Some(icc) = IccSdr::new(profile, transform) {
///     icc.apply(&[20, 40, 80, 255], &mut [0; 4]);
/// }
/// # }
/// ```
pub struct IccSdr {
    grid: Arc<IccGrid>,
    matrix: SdrMatrix,
}

impl IccSdr {
    /// Prepares calibration for a gamma 2.2 SDR transform without tone mapping.
    pub fn new(profile: &IccProfile, transform: &Transform) -> Option<Self> {
        if !is_sdr_transform(transform) {
            return None;
        }

        let signals: [f32; 256] = std::array::from_fn(|code| code as f32 / 255.);
        let grid = IccGrid::new(profile, false, &signals)?;
        let matrix = sdr_matrix(transform);

        Some(Self { grid, matrix })
    }

    /// Updates tuning while keeping the profile grid available to the shader.
    ///
    /// Panics unless the transform uses gamma 2.2 without tone mapping.
    pub fn set_transform(&mut self, transform: &Transform) {
        assert!(is_sdr_transform(transform));
        self.matrix = sdr_matrix(transform);
    }

    /// Returns the profile grid shared with the shader.
    pub fn grid(&self) -> &Arc<IccGrid> {
        &self.grid
    }

    /// Corrects a packed row into an output slice of the same length.
    pub fn apply(&self, source: &[u8], target: &mut [u8]) {
        self.grid.0.sdr(source, target, &self.matrix);
    }
}

/// Display LUT correction for full-range packed ten-bit PQ.
///
/// ```
/// # use stilra_color::{IccPq, IccProfile};
/// # fn correct(profile: &IccProfile) {
/// if let Some(icc) = IccPq::new(profile, 1_000.) {
///     icc.apply(&mut [0; 16]);
/// }
/// # }
/// ```
pub struct IccPq {
    grid: Arc<IccGrid>,
    encode: Box<[u16; ENCODE_SIZE]>,
}

impl IccPq {
    /// Prepares the correction for an output peak in nits.
    pub fn new(profile: &IccProfile, peak: f32) -> Option<Self> {
        if !peak.is_finite() {
            return None;
        }

        let peak = peak.clamp(1., 10_000.);
        let signals: [f32; PQ_CODES] = std::array::from_fn(|code| {
            let light = pq_decode(code as f32 / (PQ_CODES - 1) as f32);
            (light / peak).clamp(0., 1.).powf(1. / 2.2)
        });
        let grid = IccGrid::new(profile, true, &signals)?;
        let encode = (0..ENCODE_SIZE)
            .map(|code| {
                let light = (code as f32 / (ENCODE_SIZE - 1) as f32).powf(2.2) * peak;
                (pq_encode(light) * (PQ_CODES - 1) as f32).round() as u16
            })
            .collect::<Vec<_>>()
            .into_boxed_slice()
            .try_into()
            .expect("PQ encoder table length");

        Some(Self { grid, encode })
    }

    /// Returns the profile grid shared with the shader.
    pub fn grid(&self) -> &Arc<IccGrid> {
        &self.grid
    }

    /// Corrects a packed row in place, retaining the upper two bits.
    pub fn apply(&self, pixels: &mut [u32]) {
        self.grid.0.pq(pixels, &self.encode);
    }
}

pub(crate) fn is_sdr_transform(transform: &Transform) -> bool {
    transform.src.kind == Transfer::Gamma22
        && transform.dst.kind == Transfer::Gamma22
        && transform.tone.is_none()
}

fn sdr_matrix(transform: &Transform) -> SdrMatrix {
    let shader = transform.shader();
    let matrix = transform.linear_matrix();
    let peak = shader.dst[0].min(shader.dst[1]);
    let rows = transform.rows();
    let decode: [f32; 256] = std::array::from_fn(|code| transform.src.decode(code as f32 / 255.));
    let contributions = Box::new(std::array::from_fn(|axis| {
        decode.map(|light| {
            let [r, g, b] = matrix.map(|row| row[axis] * light);
            [r, g, b, 0.]
        })
    }));
    let last = peak.to_bits() >> CODE_SHIFT;
    let encode = (0..SdrMatrix::CODE_BINS as u32).map(|bin| {
        let start = bin << CODE_SHIFT;

        if bin <= SdrMatrix::CODE_BASE {
            return start.wrapping_neg();
        }

        if bin > last {
            return (255_u32 << CODE_SHIFT).wrapping_sub(start);
        }

        let low = rows.sdr_code(f32::from_bits(start));
        let next = rows.sdr_code(f32::from_bits(start + BIN_SIZE - 1));
        let mut right = BIN_SIZE;

        if next != low {
            debug_assert_eq!(next - low, 1);
            let mut left = 0;

            while left < right {
                let mid = (left + right) / 2;

                if rows.sdr_code(f32::from_bits(start + mid)) == low {
                    left = mid + 1;
                } else {
                    right = mid;
                }
            }
        }

        // Crossing the threshold carries into the next code.
        (((u32::from(low) + 1) << CODE_SHIFT) - right).wrapping_sub(start)
    });

    SdrMatrix::new(
        contributions,
        encode
            .collect::<Vec<_>>()
            .into_boxed_slice()
            .try_into()
            .expect("SDR encoder table length"),
        shader.dst_y,
        peak,
    )
}
