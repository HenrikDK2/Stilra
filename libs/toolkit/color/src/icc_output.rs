//! Prepared display correction for packed SDR and PQ output.

use crate::{IccProfile, Transfer, Transform, pq_decode, pq_encode};
use std::sync::{Arc, OnceLock};
use stilra_sys_pixels::color_lut::{Grid, SdrMatrix};

const PQ_CODES: usize = 1024;
const ENCODE_SIZE: usize = 16_384;
const CODE_SHIFT: u32 = SdrMatrix::CODE_SHIFT;
const BIN_SIZE: u32 = 1 << CODE_SHIFT;

/// Shared RGB correction grid with blue varying fastest.
///
/// ```text
/// let (edge, texels) = icc.grid().texels();
/// assert_eq!((edge as usize).pow(3), texels.len());
/// ```
pub struct IccGrid {
    side: usize,
    vertices: Arc<[[f32; 4]]>,
}

impl IccGrid {
    fn new(profile: &IccProfile, hdr: bool) -> Option<Arc<Self>> {
        let (side, nodes) = profile.lut_grid(hdr)?;
        let vertices = nodes.iter().map(|&[r, g, b]| [r, g, b, 0.]).collect();

        Some(Arc::new(Self { side, vertices }))
    }

    /// Returns the grid edge and its RGBA32F texels.
    pub fn texels(&self) -> (u32, &[[f32; 4]]) {
        (self.side as u32, &self.vertices)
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
    sampler: OnceLock<Grid>,
    matrix: OnceLock<SdrMatrix>,
    transform: Transform,
}

impl IccSdr {
    /// Prepares calibration for a gamma 2.2 SDR transform without tone mapping.
    pub fn new(profile: &IccProfile, transform: &Transform) -> Option<Self> {
        if !is_sdr_transform(transform) {
            return None;
        }

        let grid = IccGrid::new(profile, false)?;
        Some(Self {
            grid,
            sampler: OnceLock::new(),
            matrix: OnceLock::new(),
            transform: transform.clone(),
        })
    }

    /// Updates tuning while keeping the profile grid available to the shader.
    ///
    /// Panics unless the transform uses gamma 2.2 without tone mapping.
    pub fn set_transform(&mut self, transform: &Transform) {
        assert!(is_sdr_transform(transform));
        self.transform = transform.clone();
        self.matrix.take();
    }

    /// Returns the profile grid shared with the shader.
    pub fn grid(&self) -> &Arc<IccGrid> {
        &self.grid
    }

    /// Corrects a packed row into an output slice of the same length.
    pub fn apply(&self, source: &[u8], target: &mut [u8]) {
        let matrix = self.matrix.get_or_init(|| sdr_matrix(&self.transform));
        let sampler = self.sampler.get_or_init(|| {
            let signals: [f32; 256] = std::array::from_fn(|code| code as f32 / 255.);
            Grid::shared(self.grid.side, self.grid.vertices.clone(), &signals)
        });
        sampler.sdr(source, target, matrix);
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
    sampler: OnceLock<Grid>,
    encode: OnceLock<Box<[u16; ENCODE_SIZE]>>,
    peak: f32,
}

impl IccPq {
    /// Prepares the correction for an output peak in nits.
    pub fn new(profile: &IccProfile, peak: f32) -> Option<Self> {
        if !peak.is_finite() {
            return None;
        }

        let peak = peak.clamp(1., 10_000.);
        let grid = IccGrid::new(profile, true)?;
        Some(Self {
            grid,
            sampler: OnceLock::new(),
            encode: OnceLock::new(),
            peak,
        })
    }

    /// Returns the profile grid shared with the shader.
    pub fn grid(&self) -> &Arc<IccGrid> {
        &self.grid
    }

    /// Corrects a packed row in place, retaining the upper two bits.
    pub fn apply(&self, pixels: &mut [u32]) {
        let encode = self.encode.get_or_init(|| {
            let peak = self.peak;
            (0..ENCODE_SIZE)
                .map(|code| {
                    let light = (code as f32 / (ENCODE_SIZE - 1) as f32).powf(2.2) * peak;
                    (pq_encode(light) * (PQ_CODES - 1) as f32).round() as u16
                })
                .collect::<Vec<_>>()
                .into_boxed_slice()
                .try_into()
                .expect("PQ encoder table length")
        });
        let sampler = self.sampler.get_or_init(|| {
            let signals: [f32; PQ_CODES] = std::array::from_fn(|code| {
                let light = pq_decode(code as f32 / (PQ_CODES - 1) as f32);
                (light / self.peak).clamp(0., 1.).powf(1. / 2.2)
            });
            Grid::shared(self.grid.side, self.grid.vertices.clone(), &signals)
        });
        sampler.pq(pixels, encode);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ColorDescription, Options};

    fn reverse_profile(tags: &[([u8; 4], u8)]) -> IccProfile {
        let mut bytes = vec![0; 132 + tags.len() * 12];
        bytes[16..20].copy_from_slice(b"RGB ");
        bytes[20..24].copy_from_slice(b"XYZ ");
        bytes[36..40].copy_from_slice(b"acsp");
        bytes[128..132].copy_from_slice(&(tags.len() as u32).to_be_bytes());
        for (i, (name, value)) in tags.iter().enumerate() {
            let mut lut = vec![0; 48];
            lut[..4].copy_from_slice(b"mft1");
            lut[8..11].copy_from_slice(&[3, 3, 2]);
            for _ in 0..3 {
                lut.extend(0..=255);
            }

            lut.extend([*value; 24]);
            for _ in 0..3 {
                lut.extend(0..=255);
            }

            let offset = bytes.len() as u32;
            let at = 132 + 12 * i;
            bytes[at..at + 4].copy_from_slice(name);
            bytes[at + 4..at + 8].copy_from_slice(&offset.to_be_bytes());
            bytes[at + 8..at + 12].copy_from_slice(&(lut.len() as u32).to_be_bytes());
            bytes.extend(lut);
        }
        IccProfile::parse(&bytes).unwrap()
    }

    #[test]
    fn relative_reverse_table_wins_and_perceptual_remains_a_fallback() {
        let sdr = ColorDescription::default();
        let transform = Transform::new(&sdr, &sdr, Options::default());
        for (tags, expected) in [
            (&[(*b"B2A0", 41), (*b"B2A1", 89)][..], 89),
            (&[(*b"B2A0", 41)][..], 41),
        ] {
            let profile = reverse_profile(tags);
            let correction = IccSdr::new(&profile, &transform).unwrap();
            let (side, texels) = correction.grid().texels();
            assert_eq!(side, 17);
            assert_eq!((texels[0][0] * 255.).round() as u8, expected);
            assert!(correction.matrix.get().is_none());
            assert!(correction.sampler.get().is_none());

            let pq = IccPq::new(&profile, 1000.).unwrap();
            assert_eq!(pq.grid().texels().0, side);
            assert!(pq.encode.get().is_none());
            assert!(pq.sampler.get().is_none());
            pq.apply(&mut [0]);
            assert!(pq.encode.get().is_some());

            let mut pixel = [0; 4];
            correction.apply(&[10, 20, 30, 255], &mut pixel);
            assert!(correction.matrix.get().is_some());
            assert_eq!(
                correction.sampler.get().unwrap().texels().1.as_ptr(),
                texels.as_ptr()
            );
            assert_eq!(
                pq.sampler.get().unwrap().texels().1.as_ptr(),
                pq.grid().texels().1.as_ptr()
            );
            assert_eq!(pixel, [expected, expected, expected, 255]);
        }
    }
}
